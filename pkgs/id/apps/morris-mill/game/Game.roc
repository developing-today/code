# Morris Mill. Nine junctions, three stones each, thirty completed turns.
Model : {
    board : List(Str),
    cursor : U64,
    held : U64,
    moves : List(U64),
    outcome : Str,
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
    board: List.repeat(".", 9),
    cursor: 0,
    held: 9,
    moves: [],
    outcome: "in_progress",
}

turn : Model -> Str
turn = |m| if List.len(m.moves) % 2 == 0 { "A" } else { "B" }

at : List(Str), U64 -> Str
at = |board, i| match List.get(board, i) {
    Ok(mark) => mark
    Err(_) => "."
}

stones : List(Str), Str -> U64
stones = |board, side| List.len(List.keep_if(board, |mark| mark == side))

line : List(Str), Str, U64, U64 -> Bool
line = |board, side, i, step|
    at(board, i) == side and at(board, i + step) == side and at(board, i + 2 * step) == side

mill : List(Str), Str -> Bool
mill = |board, side|
    line(board, side, 0, 4) or line(board, side, 2, 2)
    or List.any([0, 1, 2], |i| line(board, side, i * 3, 1) or line(board, side, i, 3))

# Only the central hub has diagonal connections.
linked : U64, U64 -> Bool
linked = |i, j|
    i == 4 or j == 4 or i + 3 == j or j + 3 == i
    or (i / 3 == j / 3 and (i + 1 == j or j + 1 == i))

nodes : List(U64)
nodes = [0, 1, 2, 3, 4, 5, 6, 7, 8]

mobile : List(Str), Str, U64 -> Bool
mobile = |board, side, i|
    at(board, i) == side and List.any(nodes, |j| at(board, j) == "." and linked(i, j))

valid_hand : Model -> Bool
valid_hand = |m|
    m.held == 9 or (List.len(m.moves) >= 6 and m.held < 9 and mobile(m.board, turn(m), m.held))

# The first six codes are destinations. After placement, the high
# base-nine digit identifies the source plus one.
commit : Model, U64 -> Model
commit = |m, code| {
    side = turn(m)
    dst = code % 9
    src = if code < 9 { 9 } else { code / 9 - 1 }
    placing = List.len(m.moves) < 6
    legal = if placing { code < 9 } else { src < 9 and at(m.board, src) == side and linked(src, dst) }
    if m.outcome != "in_progress" or !legal or at(m.board, dst) != "." {
        m
    } else {
        board = List.map_with_index(m.board, |stone, i|
            if i == dst { side } else if i == src { "." } else { stone })
        moves = List.append(m.moves, code)
        rival = if side == "A" { "B" } else { "A" }
        blocked = List.len(moves) >= 6 and !List.any(nodes, |i| mobile(board, rival, i))
        outcome = if mill(board, side) or blocked { side }
            else if List.len(moves) >= 30 { "draw" }
            else { "in_progress" }
        { board: board, cursor: dst, held: 9, moves: moves, outcome: outcome }
    }
}

update : Model, U64, Str -> Model
update = |m, pid, key|
    if pid == 0 { m }
    else if key == "reset" { init(0) }
    else if m.outcome != "in_progress" { m }
    else if key == "a" and m.cursor % 3 > 0 { { ..m, cursor: m.cursor - 1 } }
    else if key == "d" and m.cursor % 3 < 2 { { ..m, cursor: m.cursor + 1 } }
    else if key == "w" and m.cursor >= 3 { { ..m, cursor: m.cursor - 3 } }
    else if key == "s" and m.cursor < 6 { { ..m, cursor: m.cursor + 3 } }
    else if key == "z" { { ..m, held: 9 } }
    else if key != "x" { m }
    else if List.len(m.moves) < 6 { commit(m, m.cursor) }
    else if m.held < 9 { commit(m, (m.held + 1) * 9 + m.cursor) }
    else if mobile(m.board, turn(m), m.cursor) { { ..m, held: m.cursor } }
    else { m }

status : Model -> Str
status = |m|
    if m.outcome == "in_progress" { "${turn(m)} to play" }
    else if m.outcome == "draw" { "Draw" }
    else { "${m.outcome} wins" }

cell : Model, U64 -> Str
cell = |m, i| {
    stone = at(m.board, i)
    mark = if m.held != i { stone } else if stone == "A" { "a" } else { "b" }
    if m.cursor == i { "[${mark}]" } else { " ${mark} " }
}

row : Model, U64 -> Str
row = |m, i| "${cell(m, i)}--${cell(m, i + 1)}--${cell(m, i + 2)}"

view : Model -> Str
view = |m| {
    count = List.len(m.moves)
    hint = if m.outcome != "in_progress" { "reset for a new mill" }
        else if count < 6 { "x place on a free junction" }
        else if m.held == 9 { "x select a movable stone" }
        else { "x slide one link   z cancel" }
    grid = "${row(m, 0)}\n | \\  |  / | \n${row(m, 3)}\n | /  |  \\ | \n${row(m, 6)}"
    "MORRIS MILL  ${status(m)}\nTurns ${count.to_str()}/30  Line up three\n${grid}\nWASD move []\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| {
    a = stones(m.board, "A")
    b = stones(m.board, "B")
    "{\"turns\":${List.len(m.moves).to_str()},\"a_stones\":${a.to_str()},\"b_stones\":${b.to_str()},\"app_result\":{\"app_id\":\"morris-mill\",\"result_kind\":\"match\",\"players\":[\"A\",\"B\"],\"outcome\":\"${m.outcome}\",\"summary\":\"${status(m)}\"}}"
}

# Two decimal digits per code. Replaying a canonical transcript also
# validates moves that depend on earlier turns and rejects trailing data.
pair : U64 -> Str
pair = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

snapshot : Model -> Str
snapshot = |m| {
    start = "M1${pair(m.cursor)}${pair(m.held)}"
    List.fold(m.moves, start, |s, n| "${s}${pair(n)}")
}

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

number : List(U8), U64 -> U64
number = |bytes, i| match U64.from_str(as_text(List.sublist(bytes, { start: i, len: 2 }))) {
    Ok(n) => n
    Err(_) => 99
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    if size < 6 or size > 66 or size % 2 != 0 {
        init(0)
    } else {
        actions = List.map_with_index(List.repeat("", (size - 6) / 2), |_slot, i| number(bytes, 6 + i * 2))
        replay = List.fold(actions, init(0), commit)
        cursor = number(bytes, 2)
        candidate = { ..replay, cursor: cursor, held: number(bytes, 4) }
        frozen = replay.outcome != "in_progress" and replay != candidate
        if cursor >= 9 or frozen or !valid_hand(candidate) or snapshot(candidate) != text {
            init(0)
        } else {
            candidate
        }
    }
}

play : Str -> Model
play = |keys| List.fold(Str.to_utf8(keys), init(0), |m, byte| update(m, 1, as_text([byte])))

finish = play("xsxwdxssdxwxsaaxwddxwx")

expect finish.outcome == "A" and Str.contains(records(finish), "\"outcome\":\"A\"")
expect update(finish, 1, "x") == finish and update(finish, 1, "reset") == init(0)
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}00") == init(0)
expect restore("junk") == init(0) and restore("M19999") == init(0)
expect update(init(0), 0, "x") == init(0) and update(init(0), 1, "tick") == init(0)

# A places on 0, 1 and 5, then slides from 5 to 2.
expect List.len(finish.moves) == 7 and line(finish.board, "A", 0, 1)
expect stones(finish.board, "A") == 3 and stones(finish.board, "B") == 3
expect play("xx") == play("x") and !linked(2, 3) and linked(0, 4)
expect {
    picked = play("xsxwdxssdxwxsaaxwddx")
    picked.held == 5 and restore(snapshot(picked)) == picked
    and update(picked, 1, "z").held == 9
    and commit(picked, 60) == picked
}
expect play("xsxwdxsxwdx").outcome == "A"
expect restore("M1000000") == init(0)

# Repeat the same pair of slides and their reversals six times.
expect {
    placed = play("xsxwdxssdxwxsaax")
    tied = List.fold(List.repeat([20, 85, 28, 53], 6), placed, |m, cycle| List.fold(cycle, m, commit))
    tied.outcome == "draw" and List.len(tied.moves) == 30 and restore(snapshot(tied)) == tied
}
