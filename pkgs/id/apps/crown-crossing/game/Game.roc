# Crown Crossing. Each pawn advances one rank on every legal move,
# so even without captures there are at most 8 * 3 steps.
Model : {
    board : List(Str),
    cursor : U64,
    moves : List(U64),
    outcome : Str,
    note : Str,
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
    board: [
        "B", "B", "B", "B",
        ".", ".", ".", ".",
        ".", ".", ".", ".",
        "A", "A", "A", "A",
    ],
    cursor: 12,
    moves: [],
    outcome: "in_progress",
    note: "Reach the far rank or block all",
}

turn : Model -> Str
turn = |m| if List.len(m.moves) % 2 == 0 { "A" } else { "B" }

at : List(Str), U64 -> Str
at = |board, i| match List.get(board, i) {
    Ok(mark) => mark
    Err(_) => "."
}

pawns : List(Str), Str -> U64
pawns = |board, side| List.len(List.keep_if(board, |mark| mark == side))

# Straight, screen-left capture, screen-right capture. Return the
# sentinel 16 when a file wraps, a pawn is pinned or a target is wrong.
target : List(Str), Str, U64, U64 -> U64
target = |board, side, i, action| {
    a = side == "A"
    if i >= 16 or at(board, i) != side or action > 2 {
        16
    } else if (a and i < 4) or (!a and i >= 12) {
        16
    } else if (action == 1 and i % 4 == 0) or (action == 2 and i % 4 == 3) {
        16
    } else {
        step = if a { i - 4 } else { i + 4 }
        dst = if action == 0 { step } else if action == 1 { step - 1 } else { step + 1 }
        expected = if action == 0 { "." } else if a { "B" } else { "A" }
        if at(board, dst) == expected { dst } else { 16 }
    }
}

mobile : List(Str), Str -> Bool
mobile = |board, side| {
    choices = List.map_with_index(board, |mark, i|
        mark == side and List.any([0, 1, 2], |action| target(board, side, i, action) < 16))
    List.any(choices, |ok| ok)
}

# Low four bits give the source. Each action has its own bank of 16.
commit : Model, U64 -> Model
commit = |m, code| {
    side = turn(m)
    src = code % 16
    action = code / 16
    dst = target(m.board, side, src, action)
    if m.outcome != "in_progress" or dst >= 16 {
        m
    } else {
        board = List.map_with_index(m.board, |pawn, i|
            if i == src { "." } else if i == dst { side } else { pawn })
        rival = if side == "A" { "B" } else { "A" }
        crowned = if side == "A" { dst < 4 } else { dst >= 12 }
        trapped = !mobile(board, rival)
        outcome = if crowned or trapped { side } else { "in_progress" }
        note = if crowned { "${side} crowned / reset to replay" }
            else if trapped { "${rival} blocked / reset to replay" }
            else if action > 0 { "${side} captured a rival pawn" }
            else { "Reach the far rank or block all" }
        { board: board, cursor: dst, moves: List.append(m.moves, code), outcome: outcome, note: note }
    }
}

update : Model, U64, Str -> Model
update = |m, pid, key|
    if pid == 0 { m }
    else if key == "reset" { init(0) }
    else if m.outcome != "in_progress" { m }
    else if key == "a" and m.cursor % 4 > 0 { { ..m, cursor: m.cursor - 1 } }
    else if key == "d" and m.cursor % 4 < 3 { { ..m, cursor: m.cursor + 1 } }
    else if key == "w" and m.cursor >= 4 { { ..m, cursor: m.cursor - 4 } }
    else if key == "s" and m.cursor < 12 { { ..m, cursor: m.cursor + 4 } }
    else if key == "x" { commit(m, m.cursor) }
    else if key == "z" { commit(m, m.cursor + 16) }
    else if key == "f" { commit(m, m.cursor + 32) }
    else { m }

status : Model -> Str
status = |m|
    if m.outcome == "in_progress" { "${turn(m)} to play" }
    else { "${m.outcome} wins" }

hint : Model -> Str
hint = |m| {
    side = turn(m)
    if m.outcome != "in_progress" {
        m.note
    } else if at(m.board, m.cursor) != side {
        "Move [] to a ${side} pawn"
    } else {
        x = if target(m.board, side, m.cursor, 0) < 16 { "x walk " } else { "" }
        z = if target(m.board, side, m.cursor, 1) < 16 { "z take L " } else { "" }
        f = if target(m.board, side, m.cursor, 2) < 16 { "f take R" } else { "" }
        if x == "" and z == "" and f == "" { "Blocked / choose another pawn" }
        else { "${x}${z}${f}" }
    }
}

axis : List(U64)
axis = [0, 1, 2, 3]

view : Model -> Str
view = |m| {
    grid = List.fold(axis, "", |acc, row| {
        cells = List.fold(axis, "", |s, col| {
            i = row * 4 + col
            pawn = at(m.board, i)
            if m.cursor == i { "${s}[${pawn}]" } else { "${s} ${pawn} " }
        })
        "${acc}\n${cells}"
    })
    a = pawns(m.board, "A")
    b = pawns(m.board, "B")
    info = if m.outcome == "in_progress" { m.note } else { "Court closed" }
    "CROWN CROSSING  ${status(m)}\nA up ${a.to_str()}   B down ${b.to_str()}   Moves ${List.len(m.moves).to_str()}${grid}\n${info}\nWASD move []   L/R screen sides\n${hint(m)}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| {
    a = pawns(m.board, "A")
    b = pawns(m.board, "B")
    "{\"turns\":${List.len(m.moves).to_str()},\"a_pawns\":${a.to_str()},\"b_pawns\":${b.to_str()},\"app_result\":{\"app_id\":\"crown-crossing\",\"result_kind\":\"match\",\"players\":[\"A\",\"B\"],\"outcome\":\"${m.outcome}\",\"summary\":\"${status(m)}\"}}"
}

# Two decimal digits per code. Replaying a canonical transcript also
# validates moves that depend on earlier turns and rejects trailing data.
pair : U64 -> Str
pair = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

snapshot : Model -> Str
snapshot = |m| {
    start = "C1${pair(m.cursor)}"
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
    if size < 4 or size > 52 or size % 2 != 0 {
        init(0)
    } else {
        actions = List.map_with_index(List.repeat("", (size - 4) / 2), |_slot, i| number(bytes, 4 + i * 2))
        replay = List.fold(actions, init(0), commit)
        cursor = number(bytes, 2)
        candidate = { ..replay, cursor: cursor }
        frozen = replay.outcome != "in_progress" and replay != candidate
        if cursor >= 16 or frozen or snapshot(candidate) != text {
            init(0)
        } else {
            candidate
        }
    }
}

play : Str -> Model
play = |keys| List.fold(Str.to_utf8(keys), init(0), |m, byte| update(m, 1, as_text([byte])))

finish = play("xwwdddxaaasxdddxwaaaf")

expect finish.outcome == "A" and Str.contains(records(finish), "\"outcome\":\"A\"")
expect update(finish, 1, "x") == finish and update(finish, 1, "reset") == init(0)
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}00") == init(0)
expect restore("junk") == init(0) and restore("C19999") == init(0)
expect update(init(0), 0, "x") == init(0) and update(init(0), 1, "tick") == init(0)

# A advances along the left file, then takes B on the top rank.
expect finish.cursor == 1 and pawns(finish.board, "B") == 3 and pawns(finish.board, "A") == 4
expect finish.moves == [12, 3, 8, 7, 36]
expect play("zf") == init(0) and play("xwwx").outcome == "in_progress"
expect {
    faced = play("xwwxs")
    update(faced, 1, "x") == faced and restore(snapshot(faced)) == faced
}
expect {
    before = play("xwwdddxaaasxdddxwaaa")
    update(before, 1, "z") == before and update(before, 1, "x") == before
    and target(before.board, "A", 4, 2) == 1
}
expect !mobile([".", ".", ".", ".", "B", ".", ".", ".", "A", ".", ".", ".", ".", ".", ".", "."], "B")
expect restore("C11244") == init(0)
