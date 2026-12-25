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
    cpu : Bool,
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
    cpu: Bool.True,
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
raw_build : Model, U64 -> Model
raw_build = |m, code| {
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
                cpu: m.cpu,
            }
        }
    }
}

## The CPU (O by default, so solo is playable) takes the legal build
## with the best score swing, doubles included; ties keep the first.
cpu_move : Model -> Model
cpu_move = |m| {
    best = List.fold([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31], { code: 32, swing: 0 - 999 }, |acc, code|
        if legal(m, code % 16, code >= 16) {
            after = raw_build(m, code)
            swing = (after.score.o.to_i64_wrap() - after.score.x.to_i64_wrap()) - (m.score.o.to_i64_wrap() - m.score.x.to_i64_wrap())
            if swing > acc.swing { { code: code, swing: swing } } else { acc }
        } else { acc })
    if best.code >= 32 { m } else { raw_build(m, best.code) }
}

build : Model, U64 -> Model
build = |m, code| {
    after = raw_build(m, code)
    if after.cpu and List.len(after.moves) > List.len(m.moves) and List.len(after.moves) < 12 and turn(after) == "O" {
        cpu_move(after)
    } else { after }
}

## Undo the last turn (a full round against the CPU) by replay.
undo : Model -> Model
undo = |m| {
    drop = if m.cpu and List.len(m.moves) >= 2 { 2 } else { 1 }
    if List.is_empty(m.moves) { m } else {
        kept = List.take_first(m.moves, List.len(m.moves) - drop)
        replayed = List.fold(kept, { ..init(0), cpu: Bool.False }, |acc, code| raw_build(acc, code))
        { ..replayed, cpu: m.cpu, cursor: m.cursor }
    }
}

## Best legal code for the side to move (same swing the CPU uses);
## the hint key parks the cursor there.
best_code : Model -> U64
best_code = |m| {
    sign = if turn(m) == "X" { 1 } else { 0 - 1 }
    best = List.fold([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31], { code: 32, swing: 0 - 999 }, |acc, code|
        if legal(m, code % 16, code >= 16) {
            after = raw_build(m, code)
            swing = sign * ((after.score.x.to_i64_wrap() - after.score.o.to_i64_wrap()) - (m.score.x.to_i64_wrap() - m.score.o.to_i64_wrap()))
            if swing > acc.swing { { code: code, swing: swing } } else { acc }
        } else { acc })
    best.code
}

canon : Str -> Str
canon = |ev|
    if ev == "W" or ev == "up" { "w" }
    else if ev == "S" or ev == "down" { "s" }
    else if ev == "A" or ev == "left" { "a" }
    else if ev == "D" or ev == "right" { "d" }
    else if ev == "X" or ev == "build" or ev == "place" or ev == "enter" or ev == "space" { "x" }
    else if ev == "Z" or ev == "double" { "z" }
    else if ev == "C" or ev == "cpu" or ev == "solo" or ev == "2p" { "c" }
    else { ev }

update : Model, U64, Str -> Model
update = |m, pid, raw|
    if pid == 0 {
        m
    } else {
        ev = canon(raw)
        if ev == "reset" {
            { ..init(0), cpu: m.cpu }
        } else if ev == "next" and List.len(m.moves) >= 12 {
            { ..init(0), cpu: m.cpu }
        } else if ev == "h" or ev == "hint" {
            code = best_code(m)
            if code < 32 { { ..m, cursor: code % 16 } } else { m }
        } else if ev == "undo" {
            undo(m)
        } else if ev == "c" {
            toggled = { ..m, cpu: !m.cpu }
            if toggled.cpu and List.len(m.moves) < 12 and turn(m) == "O" { cpu_move(toggled) } else { toggled }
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
    mode = if m.cpu { "CPU plays O" } else { "2P hotseat" }
    "CAIRN  ${List.len(m.moves).to_str()}/12  ${status(m)}  ${mode}\nX ${m.score.x.to_str()}   O ${m.score.o.to_str()}   +2 per line${rows}\n  ${columns}\nDoubles  X:${dx}  O:${do_left}\n[<][^][v][>] move  [build] x  [double] z  [hint] h  [undo]  [cpu] c toggles CPU  [next]\n${hint(m)}"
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
    flag = if m.cpu { 83 } else { 72 }
    bytes = List.fold(m.moves, [67, 50, flag, letter(m.cursor)], |acc, n| List.append(acc, letter(n)))
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }
}

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    legacy = List.get(bytes, 1) == Ok(49)
    head = if legacy { 3 } else { 4 }
    cpu = List.get(bytes, 2) == Ok(83)
    if List.len(bytes) < head or List.len(bytes) > head + 12 or (!legacy and List.get(bytes, 1) != Ok(50)) {
        init(0)
    } else {
        match List.get(bytes, head - 1) {
            Err(_) => init(0)
            Ok(cursor_byte) => {
                cursor = decode(cursor_byte)
                replay = List.fold(List.drop_first(bytes, head), { ..init(0), cpu: Bool.False }, |m, b| raw_build(m, decode(b)))
                candidate = { ..replay, cursor: cursor, cpu: if legacy { Bool.False } else { cpu } }
                if cursor < 16 and (snapshot(candidate) == s or (legacy and snapshot({ ..candidate, cpu: Bool.True }) != s and List.len(candidate.moves) == List.len(bytes) - 3)) { candidate } else { init(0) }
            }
        }
    }
}

play : List(Str) -> Model
play = |keys| List.fold(keys, init(0), |m, k| update(m, 1, k))

# Oracle: X owns 3+3+1 and takes row 0 and column 2. O owns 3+3 and
# takes row 1. Columns 0 and 1 tie and neither earns a bonus for them.
finish = play(["c",
    "z", "s", "x", "w", "x", "s", "x",
    "w", "d", "x", "s", "a", "x",
    "w", "d", "x", "s", "x", "w", "x", "s", "x",
    "w", "d", "x", "s", "a", "x",
])

expect finish.score == { x: 11, o: 8 } and outcome(finish) == "X"
expect Str.contains(records(finish), "\"outcome\":\"X\"")
expect update(finish, 1, "w") == finish and update(finish, 1, "reset") == { ..init(0), cpu: Bool.False }
expect snapshot(finish) == "C2HFaEAEBEBFBFCF" and restore(snapshot(finish)) == finish and restore("C1FaEAEBEBFBFCF") == finish

# Oracle: a single centre pile controls both intersecting lines. Only a
# neighbouring stack tall enough can displace it, never a diagonal.
expect play(["c", "d", "s", "x"]).score == { x: 5, o: 0 }
expect {
    m = play(["c", "x", "d", "x"])
    captured = update(m, 1, "x")
    pile(captured.board, 1) == { owner: "X", height: 2 } and captured.score == { x: 9, o: 0 }
}
expect {
    small = play(["c", "x", "d", "z"])
    diagonal = play(["c", "x", "d", "s", "x"])
    wrapped = play(["c", "d", "d", "d", "x", "s", "a", "a", "a", "x"])
    update(small, 1, "x") == small and update(diagonal, 1, "x") == diagonal and update(wrapped, 1, "x") == wrapped
}
expect {
    summit = play(["c", "z", "d", "x", "a", "x"])
    update(summit, 1, "x") == summit and update(summit, 1, "z") == summit
}
expect List.all([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], |i| {
    first = build({ ..init(0), cpu: Bool.False }, i + 16)
    first.score.x == 6 and !first.double_x and restore(snapshot(first)) == first
})

# Oracle: unknown encodings, a second double and unsupported captures
# cannot be restored even if the byte count looks reasonable.
expect restore("C2BA") == init(0)
expect restore("C1aB") == init(0)
expect restore("C1CaBc") == init(0)
expect restore("C1AAA") == init(0)
expect restore("C1FaEAEBEBFBFCFA") == init(0)

expect {
    solo = play(["x"])
    List.len(solo.moves) == 2 and turn(solo) == "X" and restore(snapshot(solo)) == solo and update(solo, 1, "undo").moves == []
}
expect play(["build"]) == play(["x"]) and Str.contains(view(init(0)), "[build]")
expect update(finish, 1, "next").moves == [] and update(init(0), 1, "next") == init(0)

expect update(init(0), 1, "enter") == update(init(0), 1, "x")
expect {
    hinted = update(init(0), 1, "hint")
    legal(hinted, hinted.cursor, Bool.False) or legal(hinted, hinted.cursor, Bool.True)
}
expect Str.contains(view(init(0)), "[next]") and Str.contains(view(init(0)), "[hint]")
