# Lantern Boxes. Twelve strings of lights, four lanterns.
Model : {
    edges : List(Str),
    boxes : List(Str),
    cursor : U64,
    side : Str,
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
    edges: List.repeat(".", 12),
    boxes: List.repeat(".", 4),
    cursor: 0,
    side: "A",
    moves: [],
    outcome: "in_progress",
    note: "Close a box to play again",
}

at : List(Str), U64 -> Str
at = |items, i| match List.get(items, i) {
    Ok(mark) => mark
    Err(_) => "."
}

score : List(Str), Str -> U64
score = |boxes, side| List.len(List.keep_if(boxes, |owner| owner == side))

# Within each band of five edges the two horizontal strings come
# first, followed by the three vertical strings below them.
closed : List(Str), U64 -> Bool
closed = |edges, box| {
    i = box / 2 * 5 + box % 2
    List.all([i, i + 2, i + 3, i + 5], |k| at(edges, k) != ".")
}

seek : List(Str), U64, U64, U64 -> U64
seek = |edges, i, step, left| {
    dst = (i + step) % 12
    if left == 0 { i }
    else if at(edges, dst) == "." { dst }
    else { seek(edges, dst, step, left - 1) }
}

commit : Model, U64 -> Model
commit = |m, i|
    if m.outcome != "in_progress" or i >= 12 or at(m.edges, i) != "." {
        m
    } else {
        edges = List.map_with_index(m.edges, |old, k| if k == i { m.side } else { old })
        boxes = List.map_with_index(m.boxes, |old, k|
            if old == "." and closed(edges, k) { m.side } else { old })
        bonus = score(boxes, m.side) - score(m.boxes, m.side)
        moves = List.append(m.moves, i)
        done = List.len(moves) == 12
        a = score(boxes, "A")
        b = score(boxes, "B")
        outcome = if !done { "in_progress" }
            else if a == b { "draw" }
            else if a > b { "A" }
            else { "B" }
        side = if bonus > 0 { m.side } else if m.side == "A" { "B" } else { "A" }
        note = if done { "Festival over / reset to replay" }
            else if bonus == 2 { "Two lanterns! Play again" }
            else if bonus == 1 { "One lantern! Play again" }
            else { "Close a box to play again" }
        cursor = if done { i } else { seek(edges, i, 1, 12) }
        { edges: edges, boxes: boxes, cursor: cursor, side: side, moves: moves, outcome: outcome, note: note }
    }

update : Model, U64, Str -> Model
update = |m, pid, key|
    if pid == 0 { m }
    else if key == "reset" { init(0) }
    else if m.outcome != "in_progress" { m }
    else if key == "a" { { ..m, cursor: seek(m.edges, m.cursor, 11, 12) } }
    else if key == "d" { { ..m, cursor: seek(m.edges, m.cursor, 1, 12) } }
    else if key == "x" { commit(m, m.cursor) }
    else { m }

status : Model -> Str
status = |m|
    if m.outcome == "in_progress" { "${m.side} to play" }
    else if m.outcome == "draw" { "Draw" }
    else { "${m.outcome} wins" }

edge : Model, U64 -> Str
edge = |m, i| {
    side = at(m.edges, i)
    if m.cursor == i { "[${side}]" }
    else if side == "." { " . " }
    else if i % 5 < 2 { "-${side}-" }
    else { "|${side}|" }
}

across : Model, U64 -> Str
across = |m, i| " + ${edge(m, i)} + ${edge(m, i + 1)} + "

down : Model, U64, U64 -> Str
down = |m, i, box|
    "${edge(m, i)} ${at(m.boxes, box)} ${edge(m, i + 1)} ${at(m.boxes, box + 1)} ${edge(m, i + 2)}"

view : Model -> Str
view = |m| {
    a = score(m.boxes, "A")
    b = score(m.boxes, "B")
    grid = "${across(m, 0)}\n${down(m, 2, 0)}\n${across(m, 5)}\n${down(m, 7, 2)}\n${across(m, 10)}"
    "LANTERN BOXES   ${status(m)}\nA ${a.to_str()}  B ${b.to_str()}    Edges ${List.len(m.moves).to_str()}/12\n${grid}\n${m.note}\na d cycle gaps   x light []"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| {
    a = score(m.boxes, "A")
    b = score(m.boxes, "B")
    "{\"turns\":${List.len(m.moves).to_str()},\"a_score\":${a.to_str()},\"b_score\":${b.to_str()},\"app_result\":{\"app_id\":\"lantern-boxes\",\"result_kind\":\"match\",\"players\":[\"A\",\"B\"],\"outcome\":\"${m.outcome}\",\"summary\":\"${status(m)}\"}}"
}

# Two decimal digits per code. Replaying a canonical transcript also
# validates moves that depend on earlier turns and rejects trailing data.
pair : U64 -> Str
pair = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

snapshot : Model -> Str
snapshot = |m| {
    start = "L1${pair(m.cursor)}"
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
    if size < 4 or size > 28 or size % 2 != 0 {
        init(0)
    } else {
        actions = List.map_with_index(List.repeat("", (size - 4) / 2), |_slot, i| number(bytes, 4 + i * 2))
        replay = List.fold(actions, init(0), commit)
        cursor = number(bytes, 2)
        candidate = { ..replay, cursor: cursor }
        frozen = replay.outcome != "in_progress" and replay != candidate
        if cursor >= 12 or frozen or (replay.outcome == "in_progress" and at(replay.edges, cursor) != ".") or snapshot(candidate) != text {
            init(0)
        } else {
            candidate
        }
    }
}

play : Str -> Model
play = |keys| List.fold(Str.to_utf8(keys), init(0), |m, byte| update(m, 1, as_text([byte])))

finish = play("xxxdxxxxxxxxx")

expect finish.outcome == "B" and Str.contains(records(finish), "\"outcome\":\"B\"")
expect update(finish, 1, "x") == finish and update(finish, 1, "reset") == init(0)
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}00") == init(0)
expect restore("junk") == init(0) and restore("L19999") == init(0)
expect update(init(0), 0, "x") == init(0) and update(init(0), 1, "tick") == init(0)

# Leave the middle vertical string for last. B closes both lower
# boxes and takes the upper pair with one final string.
expect finish.boxes == ["B", "B", "B", "B"] and List.len(finish.moves) == 12
expect play("xxxxxxxxxxxx").outcome == "draw"
expect {
    almost = play("xxxdxxxxxxxx")
    almost.cursor == 3 and almost.boxes == [".", ".", "B", "B"]
    and almost.side == "B" and restore(snapshot(almost)) == almost
}
expect play("a").cursor == 11 and play("xa").cursor == 11
expect commit(play("x"), 0) == play("x")
expect restore("L10000") == init(0)
