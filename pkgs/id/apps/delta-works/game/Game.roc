import lib.RocJson

# Delta Works. Only the newest wet tiles and wet neighbours of an
# excavation need to spread. A pulse never reuses water from that pulse.
Model : {
    valley : U64,
    cells : List(Str),
    front : List(U64),
    pos : U64,
    turn : U64,
    works : U64,
    ponds : U64,
    phase : Str,
    journal : Str,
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

rows : List(U64)
rows = [0, 1, 2, 3, 4, 5, 6, 7, 8]

cols : List(U64)
cols = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]

survey : List(Str)
survey = [
    "#############",
    "#::...:...O:#",
    "##:.##:#:##:#",
    "#::.##.#..V##",
    "S........#::#",
    "##.##.##:#.:#",
    "#:..#:#..##:#",
    "#::.:....:O:#",
    "#############",
]

at : List(Str), U64 -> Str
at = |cells, i| match List.get(cells, i) {
    Ok(v) => v
    Err(_) => "#"
}

letter : List(U8), U64 -> Str
letter = |bytes, i| match List.get(bytes, i) {
    Ok(b) => match Str.from_utf8([b]) {
        Ok(s) => s
        Err(_) => ""
    }
    Err(_) => ""
}

init : U64 -> Model
init = |seed| {
    valley = seed % 4
    east = valley % 2 == 1
    south = valley >= 2
    cells = List.fold(rows, [], |acc, y| {
        line = Str.to_utf8(at(survey, if south { 8 - y } else { y }))
        List.concat(acc, List.map(cols, |x| letter(line, if east { 12 - x } else { x })))
    })
    source = if east { 64 } else { 52 }
    {
        valley: valley, cells: cells, front: [source],
        pos: if south { 97 } else { 19 },
        turn: 0, works: 0, ponds: 0, phase: "in_progress", journal: "",
    }
}

step : U64, Str -> U64
step = |i, key|
    if key == "w" and i >= 13 { i - 13 }
    else if key == "s" and i < 104 { i + 13 }
    else if key == "a" and i % 13 != 0 { i - 1 }
    else if key == "d" and i % 13 != 12 { i + 1 }
    else { i }

neighbours : U64 -> List(U64)
neighbours = |i| [step(i, "w"), step(i, "a"), step(i, "s"), step(i, "d")]

wet : Str -> Bool
wet = |tile| tile == "~" or tile == "*" or tile == "S" or tile == "!"

place : List(Str), U64, Str -> List(Str)
place = |cells, i, tile| match List.set(cells, i, tile) {
    Ok(changed) => changed
    Err(_) => cells
}

# Cursor motion is free. Reopening a bank costs another earthwork.
# A cut next to old, still water wakes those tiles for this pulse.
edit : Model -> Model
edit = |m| {
    tile = at(m.cells, m.pos)
    if m.works >= 6 or (tile != "." and tile != ":" and tile != "=") {
        m
    } else {
        cut = tile != "."
        wake = if cut {
            List.keep_if(neighbours(m.pos), |i| wet(at(m.cells, i)) and !List.any(m.front, |p| p == i))
        } else {
            []
        }
        {
            ..m, cells: place(m.cells, m.pos, if cut { "." } else { "=" }),
            front: List.concat(m.front, wake), works: m.works + 1,
        }
    }
}

# Paint on first arrival. Two inflows cannot count one pond twice.
soak : Model, U64 -> Model
soak = |m, i| {
    tile = at(m.cells, i)
    if tile == "." or tile == "O" or tile == "V" {
        mark = if tile == "." { "~" } else if tile == "O" { "*" } else { "!" }
        {
            ..m, cells: place(m.cells, i, mark), front: List.append(m.front, i),
            ponds: if tile == "O" { m.ponds + 1 } else { m.ponds },
            phase: if tile == "V" { "flooded" } else { m.phase },
        }
    } else {
        m
    }
}

pulse : Model -> Model
pulse = |m|
    if m.turn < 3 {
        m
    } else {
        List.fold(m.front, { ..m, front: [] }, |acc, i| List.fold(neighbours(i), acc, soak))
    }

coords : U64 -> Str
coords = |pos| {
    x = letter(Str.to_utf8("0123456789abc"), pos % 13)
    y = pos / 13
    "${x}${y.to_str()}"
}

advance : Model, Str -> Model
advance = |m, key| {
    next = pulse({ ..m, turn: m.turn + 1 })
    phase =
        if next.phase == "flooded" { "flooded" }
        else if next.ponds == 2 { "irrigated" }
        else if next.turn == 18 { "drought" }
        else { "in_progress" }
    { ..next, phase: phase, journal: "${m.journal}${key}${coords(m.pos)}" }
}

# Arrow glyphs / words from on-screen buttons normalize to tape keys.
normalize : Str -> Str
normalize = |key|
    if key == "^" or key == "up" { "w" }
    else if key == "<" or key == "left" { "a" }
    else if key == "v" or key == "down" { "s" }
    else if key == ">" or key == "right" { "d" }
    else if key == "work" or key == "dig" or key == "bank" or key == "enter" or key == " " { "x" }
    else if key == "wait" { "z" }
    else { key }

update : Model, U64, Str -> Model
update = |m, _pid, raw_key| {
    key = normalize(raw_key)
    if key == "reset" {
        init(m.valley)
    } else if key == "next" and m.phase == "irrigated" {
        init(m.valley + 1)
    } else if m.phase != "in_progress" {
        m
    } else if key == "x" {
        worked = edit(m)
        if worked.works == m.works { m } else { advance(worked, key) }
    } else if key == "z" {
        advance(m, key)
    } else {
        { ..m, pos: step(m.pos, key) }
    }
}

score : Model -> U64
score = |m| {
    bonus = if m.phase == "irrigated" { 500 + 25 * (6 - m.works) + 10 * (18 - m.turn) } else { 0 }
    100 * m.ponds + bonus
}

view : Model -> Str
view = |m| {
    title = "DELTA WORKS  Turn ${m.turn.to_str()}/18  Jobs ${m.works.to_str()}/6  Score ${score(m).to_str()}"
    status =
        if m.phase == "irrigated" { "Valley saved!  Score ${score(m).to_str()}  [next] new valley" }
        else if m.phase == "flooded" { "Village flooded!  [reset] to retry" }
        else if m.phase == "drought" { "Drought!  [reset] to retry" }
        else if List.any(m.front, |i| List.any(neighbours(i), |n| at(m.cells, n) == "V")) { "DANGER: water at the village gate - bank it off!" }
        else if m.turn < 3 { "Dam breaks on turn 3. Protect V!" }
        else { "Water moves one tile per turn." }
    labels = [
        "@ survey cursor",
        ": soil    # rock",
        ". channel = bank",
        "S dam     ~ water",
        "O pond    * full",
        "V village ! flood",
        "",
        "Fill both ponds",
        "Keep V dry",
    ]
    board = List.fold(rows, "", |acc, y| {
        line = List.fold(cols, "", |s, x| {
            i = 13 * y + x
            mark = if m.pos == i { "@" } else { at(m.cells, i) }
            "${s}${mark}"
        })
        "${acc}\n ${line}   ${at(labels, y)}"
    })
    tile = at(m.cells, m.pos)
    hint =
        if m.phase != "in_progress" { "reset to replay" }
        else if m.works >= 6 { "No jobs left" }
        else if tile == "." { "x build bank" }
        else if tile == ":" or tile == "=" { "x dig channel" }
        else { "No work here" }
    info = "Ponds ${m.ponds.to_str()}/2   @ on ${tile}   ${hint}"
    "${title}\n${status}${board}\n${info}\n[^][<][v][>] move   [X work]   [Z wait]   [reset]\nWork or wait costs one turn."
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

# Hash the row-major simulation and cursor, independent of the route
# taken by the engineer or the order in which fronts were discovered.
state_hash : Model -> U64
state_hash = |m| {
    board = List.fold(m.cells, "", |s, tile| "${s}${tile}")
    text = "${board}${m.valley.to_str()}${coords(m.pos)}/${m.turn.to_str()}/${m.works.to_str()}/${m.ponds.to_str()}/${m.phase}"
    List.fold(Str.to_utf8(text), 17, |n, b| (n * 257 + b.to_u64()) % 1000000007)
}

records : Model -> Str
records = |m| {
    summary = "Delta Works ${m.phase}, ${m.ponds.to_str()}/2 ponds in ${m.turn.to_str()} turns"
    result = RocJson.Object([
        { key: "app_id", value: RocJson.String("delta-works") },
        { key: "result_kind", value: RocJson.String("completion") },
        { key: "players", value: RocJson.Array([RocJson.String("engineer")]) },
        { key: "score", value: RocJson.Number(score(m).to_str()) },
        { key: "outcome", value: RocJson.String(m.phase) },
        { key: "summary", value: RocJson.String(summary) },
    ])
    doc = RocJson.Object([
        { key: "turn", value: RocJson.Number(m.turn.to_str()) },
        { key: "works", value: RocJson.Number(m.works.to_str()) },
        { key: "ponds", value: RocJson.Number(m.ponds.to_str()) },
        { key: "state_hash", value: RocJson.Number(state_hash(m).to_str()) },
        { key: "app_result", value: result },
    ])
    match RocJson.encode(doc) {
        Ok(s) => s
        Err(_) => crash "delta-works uses only fixed labels and bounded numbers"
    }
}

# D1 + valley + cursor + (order, x, y) per paid turn. Invalid actions
# and unlimited free movement never grow the save beyond 59 bytes.
snapshot : Model -> Str
snapshot = |m| "D1${m.valley.to_str()}${coords(m.pos)}${m.journal}"

digit : List(U8), U64 -> U64
digit = |bytes, i| match List.get(bytes, i) {
    Ok(b) =>
        if b >= 48 and b <= 57 { b.to_u64() - 48 }
        else if b >= 97 and b <= 99 { b.to_u64() - 87 }
        else { 13 }
    Err(_) => 13
}

position : Model, List(U8), U64 -> Model
position = |m, bytes, i| {
    x = digit(bytes, i)
    y = digit(bytes, i + 1)
    if x < 13 and y < 9 and m.phase == "in_progress" { { ..m, pos: y * 13 + x } } else { m }
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 5 or n > 59 or n % 3 != 2 {
        init(0)
    } else {
        indices = List.map_with_index(bytes, |_b, i| i)
        replay = List.fold(indices, init(digit(bytes, 2)), |m, i|
            if i >= 5 and i % 3 == 2 {
                update(position(m, bytes, i + 1), 1, letter(bytes, i))
            } else {
                m
            }
        )
        candidate = position(replay, bytes, 3)
        if snapshot(candidate) == text { candidate } else { init(0) }
    }
}

# Independent synchronous full-grid pass for tests. Read only the old
# map, including on the pulse that releases the dam. Never consult front.
reference : List(Str) -> List(Str)
reference = |cells|
    List.map_with_index(cells, |tile, i| {
        reaches = (i >= 13 and wet(at(cells, i - 13)))
            or (i < 104 and wet(at(cells, i + 13)))
            or (i % 13 > 0 and wet(at(cells, i - 1)))
            or (i % 13 < 12 and wet(at(cells, i + 1)))
        if !reaches { tile }
        else if tile == "." { "~" }
        else if tile == "O" { "*" }
        else if tile == "V" { "!" }
        else { tile }
    })

keys : Str -> List(Str)
keys = |tape| {
    bytes = Str.to_utf8(tape)
    List.map_with_index(bytes, |_b, i| letter(bytes, i))
}

play : Model, Str -> Model
play = |start, tape| List.fold(keys(tape), start, |m, k| update(m, 1, k))

agrees : U64, Str -> Bool
agrees = |seed, tape| {
    report = List.fold(keys(tape), { game: init(seed), ok: Bool.True }, |prev, k| {
        m = prev.game
        next = update(m, 1, k)
        valid = if m.turn == next.turn {
            next.cells == m.cells
        } else {
            changed = if k == "x" { edit(m) } else { m }
            expected = if next.turn >= 3 { reference(changed.cells) } else { changed.cells }
            filled = List.len(List.keep_if(expected, |p| p == "*"))
            expected == next.cells and next.ponds == filled
        }
        { game: next, ok: prev.ok and valid }
    })
    report.ok
}

route = "xsssdxaassxddddsxzzzzzzzzzzz"
won = play(init(0), route)

expect {
    start = init(0)
    play(start, "da?") == start and update(start, 0, "tick") == start and play(start, "wx").turn == 0
}
expect step(13, "a") == 13 and step(12, "d") == 12 and step(117 - 1, "s") == 116
expect {
    calm = play(init(0), "zz")
    burst = update(calm, 1, "z")
    at(calm.cells, 53) == "." and at(burst.cells, 53) == "~" and at(burst.cells, 54) == "."
}
expect {
    held = play(init(0), "aaaaasssxzzz")
    reopened = update(held, 1, "x")
    held.front == [] and reopened.front == [53] and at(reopened.cells, 53) == "~"
}
expect {
    spent = play(init(0), "xxxxxx")
    spent.works == 6 and update(spent, 1, "x") == spent
}
expect {
    loss = play(init(0), "zzzzzzzzzzzzz")
    loss.turn == 13 and loss.phase == "flooded" and play(loss, "dxz") == loss
}
expect {
    dry = play(init(0), "aaaaasssxzzzzzzzzzzzzzzzzz")
    dry.phase == "drought" and List.len(Str.to_utf8(snapshot(dry))) == 59 and restore(snapshot(dry)) == dry
}
expect won.phase == "irrigated" and won.turn == 15 and won.works == 4 and won.ponds == 2 and score(won) == 780
expect Str.contains(records(won), "\"score\":780") and update(won, 1, "reset") == init(0)
expect agrees(0, route) and agrees(0, "aaaaasssxzzzxzzzzzzzzzzzzz")
expect List.all([0, 1, 2, 3], |seed| agrees(seed, "zzzzzzzzzzzzzz"))
expect {
    early = play(init(0), "xz")
    late = play(init(0), "zx")
    snapshot(early) != snapshot(late) and state_hash(early) == state_hash(late) and state_hash(early) != state_hash(init(0))
}
expect {
    partial = play(init(0), "xsssdxaassxddddsxzzzda")
    play(restore(snapshot(partial)), "zzzzzzzz") == won and restore(snapshot(won)) == won
}
expect List.all([0, 1, 2, 3], |seed| {
    mid = play(init(seed), "xzzzzdaaw")
    restore(snapshot(mid)) == mid
})
expect play(init(0), ">v") == play(init(0), "ds") and update(init(0), 1, "work") == play(init(0), "x")
expect update(won, 1, "next") == init(1) and Str.contains(view(won), "[next]")
expect Str.contains(view(play(init(0), "zzzzzzzzzzzz")), "DANGER")
expect restore("D1100x00") == init(0) and restore("D2100") == init(0) and restore("D11c9") == init(0)
expect restore("${snapshot(won)}z97") == init(0) and restore("D11") == init(0)
