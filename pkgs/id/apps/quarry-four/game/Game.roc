# Quarry Four
import lib.RocText


Model : {
    board : List(U64), choices : List(U64), turns : List(U64),
    cursor : U64, seat : U64, humans : U64, difficulty : U64,
    seed : U64, outcome : Str,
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

axis : List(U64)
axis = [0, 1, 2, 3, 4, 5, 6]

seats : List(U64)
seats = [1, 2, 3, 4]

at : List(U64), U64 -> U64
at = |items, i| match List.get(items, i) {
    Ok(v) => v
    Err(_) => 0
}

mark : U64 -> Str
mark = |side|
    if side == 1 { "A" } else if side == 2 { "B" }
    else if side == 3 { "C" } else if side == 4 { "D" } else { "." }

init : U64 -> Model
init = |seed| {
    board: opening, choices: legal(opening, 1), turns: [],
    cursor: 0, seat: 1, humans: 1, difficulty: 2,
    seed: seed % 100, outcome: "in_progress",
}

# Directions run NW, N, NE, W, E, SW, S, SE. Adding 1 before the
# offset keeps the boundary arithmetic unsigned. 49 is off-board.
step : U64, U64 -> U64
step = |i, dir| {
    x = i % 7 + dir % 3
    y = i / 7 + dir / 3
    if x == 0 or x > 7 or y == 0 or y > 7 { 49 }
    else { (y - 1) * 7 + x - 1 }
}

source : U64 -> U64
source = |_move| 49

destination : U64, U64 -> U64
destination = |move, _side| move

opening : List(U64)
opening = List.repeat(0, 49)

# The first empty square above the floor is the only legal drop.
landing : List(U64), U64 -> U64
landing = |board, i|
    if at(board, i) == 0 { i }
    else if i < 7 { 49 }
    else { landing(board, i - 7) }

legal : List(U64), U64 -> List(U64)
legal = |board, _side|
    List.keep_if(List.map(axis, |col| landing(board, 42 + col)), |i| i < 49)

apply_move : List(U64), U64, U64 -> List(U64)
apply_move = |board, side, move|
    List.map_with_index(board, |stone, i| if i == move { side } else { stone })

ray : List(U64), U64, U64, U64 -> U64
ray = |board, side, i, dir| {
    j = step(i, dir)
    if j == 49 or at(board, j) != side { 0 }
    else { 1 + ray(board, side, j, dir) }
}

longest : List(U64), U64, U64 -> U64
longest = |board, side, i|
    List.fold([0, 1, 2, 3], 1, |best, dir| {
        count = 1 + ray(board, side, i, dir) + ray(board, side, i, 8 - dir)
        if count > best { count } else { best }
    })

finish_turn : Model, U64 -> Model
finish_turn = |m, move|
    if longest(m.board, m.seat, move) >= 4 {
        { ..m, outcome: "p${m.seat.to_str()}" }
    } else if List.len(m.turns) == 49 {
        { ..m, outcome: "draw" }
    } else {
        seat = m.seat % 4 + 1
        { ..m, choices: legal(m.board, seat), seat: seat }
    }

# The winner earns a speed bonus. Every stone banked before that
# remains on the scoreboard, including in a full-board draw.
score : Model, U64 -> U64
score = |m, side| {
    own = List.len(List.keep_if(m.board, |stone| stone == side))
    if m.outcome == "p${side.to_str()}" { 149 - List.len(m.turns) } else { own }
}

# Hard: prevent an immediate rival win and avoid propping up a
# winning reply, then optimize our own line length and centrality.
threat : List(U64), U64, U64 -> Bool
threat = |board, side, i|
    List.any(seats, |other| other != side and longest(board, other, i) >= 4)

rate : List(U64), U64, U64, U64 -> U64
rate = |board, side, move, level| {
    run = longest(board, side, move)
    col = move % 7
    middle = if col < 4 { col } else { 6 - col }
    build = run * 10 + middle
    if run >= 4 { 1000 }
    else if level == 2 { build }
    else if threat(board, side, move) { 500 }
    else if move >= 7 and threat(apply_move(board, side, move), side, move - 7) { 1 }
    else { build }
}

playing : Model -> Bool
playing = |m| m.outcome == "in_progress"

cpu : Model -> Bool
cpu = |m| playing(m) and m.seat > m.humans

# Store the index in a stable legal-move list. Replaying cannot move
# through an occupied square, fabricate a capture or bypass a pass.
commit : Model, U64 -> Model
commit = |m, i|
    if !playing(m) or i >= List.len(m.choices) {
        m
    } else {
        move = at(m.choices, i)
        board = apply_move(m.board, m.seat, move)
        turns = List.append(m.turns, i)
        landed = { ..m, board: board, cursor: 0, turns: turns, choices: [] }
        finish_turn(landed, move)
    }

# Rotate the starting candidate to break ties reproducibly. Easy
# takes that candidate outright. Other levels score every legal move.
auto_play : Model -> Model
auto_play = |m| {
    count = List.len(m.choices)
    start = (m.seed + List.len(m.turns) * 13 + m.seat * 7) % count
    if m.difficulty == 1 {
        commit(m, start)
    } else {
        order = List.map_with_index(m.choices, |_move, i| (start + i) % count)
        best = List.fold(order, { index: start, rating: 0 }, |acc, i| {
            value = rate(m.board, m.seat, at(m.choices, i), m.difficulty)
            if value > acc.rating { { index: i, rating: value } } else { acc }
        })
        commit(m, best.index)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, key|
    if pid == 0 { m }
    else if key == "reset" { init(m.seed) }
    else if !playing(m) { m }
    else if key == "u" and List.len(m.turns) == 0 { { ..m, humans: m.humans % 4 + 1 } }
    else if key == "v" and List.len(m.turns) == 0 { { ..m, difficulty: m.difficulty % 3 + 1 } }
    else if cpu(m) { if key == "c" { auto_play(m) } else { m } }
    else if key == "b" { auto_play(m) }
    else if key == "x" { commit(m, m.cursor) }
    else if key == "a" { { ..m, cursor: (m.cursor + List.len(m.choices) - 1) % List.len(m.choices) } }
    else if key == "d" { { ..m, cursor: (m.cursor + 1) % List.len(m.choices) } }
    else { m }

status : Model -> Str
status = |m|
    if cpu(m) { "CPU ${mark(m.seat)} to play" }
    else if playing(m) { "${mark(m.seat)} to play" }
    else if m.outcome == "draw" { "Draw" }
    else if m.outcome == "p1" { "A wins" }
    else if m.outcome == "p2" { "B wins" }
    else if m.outcome == "p3" { "C wins" }
    else { "D wins" }

view : Model -> Str
view = |m| {
    level = if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }
    setup = "${m.humans.to_str()} human + ${(4 - m.humans).to_str()} CPU  ${level}"
    move = at(m.choices, m.cursor)
    grid = List.fold(axis, "", |acc, row| {
        cells = List.fold(axis, "", |s, col| {
            i = row * 7 + col
            symbol = mark(at(m.board, i))
            if playing(m) and destination(move, m.seat) == i { "${s}[${symbol}]" }
            else if playing(m) and source(move) == i { "${s}(${symbol})" }
            else { "${s} ${symbol} " }
        })
        "${acc}\n${cells}"
    })
    scores = List.fold(seats, "", |s, side| "${s}${mark(side)} ${score(m, side).to_str()}  ")
    help = if !playing(m) { "reset for another match" }
        else if cpu(m) { "C computer move" }
        else { "A/D choose   X play   B auto" }
    hint = if List.len(m.turns) == 0 { "U humans   V level\n" } else { "" }
    "QUARRY FOUR   ${status(m)}\n${setup}${grid}\n${scores}\nDrop four in a line to win.\n${hint}${help}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

records : Model -> Str
records = |m| {
    next_cpu = if cpu(m) { "true" } else { "false" }
    points = List.fold(seats, "", |s, side| "${s}\"p${side.to_str()}\":${score(m, side).to_str()},")
    summary = "Quarry Four / ${status(m)} / ${List.len(m.turns).to_str()} moves"
    result = "{\"app_id\":\"quarry-four\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score(m, 1).to_str()},\"outcome\":\"${m.outcome}\",\"summary\":\"${summary}\"}"
    "{${points}\"score\":${score(m, 1).to_str()},\"turns\":${List.len(m.turns).to_str()},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${next_cpu},\"app_result\":${result}}"
}

snapshot : Model -> Str
snapshot = |m| {
    header = "Q1${RocText.zero_pad(m.seed, 2)}${RocText.zero_pad(m.humans, 2)}${RocText.zero_pad(m.difficulty, 2)}${RocText.zero_pad(m.cursor, 2)}"
    List.fold(m.turns, header, |s, n| "${s}${RocText.zero_pad(n, 2)}")
}

number : List(U8), U64 -> U64
number = |bytes, i| match Str.from_utf8(List.sublist(bytes, { start: i, len: 2 })) {
    Err(_) => 99
    Ok(s) => match U64.from_str(s) {
        Ok(n) => n
        Err(_) => 99
    }
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    if size < 10 or size > 108 or size % 2 != 0 {
        init(0)
    } else {
        humans = number(bytes, 4)
        difficulty = number(bytes, 6)
        cursor = number(bytes, 8)
        fresh = init(number(bytes, 2))
        start = { ..fresh, humans: humans, difficulty: difficulty }
        actions = List.map_with_index(List.repeat("", (size - 10) / 2), |_slot, i| number(bytes, 10 + i * 2))
        replay = List.fold(actions, start, commit)
        candidate = { ..replay, cursor: cursor }
        invalid = if cpu(replay) or !playing(replay) { cursor != 0 } else { cursor >= List.len(replay.choices) }
        if humans < 1 or humans > 4 or difficulty < 1 or difficulty > 3 or invalid or snapshot(candidate) != text {
            init(0)
        } else {
            candidate
        }
    }
}

# A legal transcript stacks a column for A, who wins first.
expect {
    m = init(9)
    hot = { ..m, humans: 4 }
    final = List.fold([0,1,2,3,0,1,2,3,0,1,2,3,0], hot, commit)
    final.outcome == "p1" and longest(final.board, 1, 21) == 4
    and score(final, 1) == 136 and score(final, 4) == 3
    and restore(snapshot(final)) == final
}

# A horizontal ray cannot leak across files. Check all four axes.
expect {
    board = List.fold([0,8,16,1,7,14,6,5], opening, |b, i| apply_move(b, 2, i))
    longest(board, 2, 24) == 4 and longest(board, 2, 21) == 4
    and step(7, 3) == 49 and step(6, 5) == 49 and ray(board, 2, 7, 3) == 0
    and longest(board, 2, 3) < 4
}

expect {
    full = List.repeat(1, 49)
    wall = List.fold([42,43,44], opening, |b, i| apply_move(b, 3, i))
    landing(full, 42) == 49 and List.len(legal(full, 1)) == 0
    and landing(wall, 42) == 35 and rate(wall, 1, 45, 3) == 500
    and rate(wall, 1, 45, 2) < 500 and rate(wall, 3, 45, 3) == 1000
    and destination(45, 1) == 45 and source(45) == 49
}

# Model oracle: the cursor stays in the legal list. A CPU and a human
# cannot act for one another. Finished boards freeze until reset.
expect {
    start = init(102)
    prev = update(start, 1, "a")
    a = update(start, 1, "x")
    b = update(a, 1, "c")
    prev.cursor + 1 == List.len(start.choices) and update(prev, 1, "d") == start
    and restore(snapshot(prev)) == prev and update(start, 1, "c") == start
    and update(start, 0, "x") == start and update(start, 1, "?") == start
    and update(a, 1, "x") == a and update(a, 1, "u") == a and update(a, 1, "v") == a
    and cpu(a) and Str.contains(records(a), "\"cpu\":true") and List.len(b.turns) == 2
    and restore(snapshot(b)) == b and commit(start, 99) == start
    and layout(start, 320, 240) == view(start) and Str.contains(wants(start), "subscribe")
}

expect {
    m = init(0)
    four = update(update(update(m, 1, "u"), 1, "u"), 1, "u")
    hard = update(four, 1, "v")
    easy = update(hard, 1, "v")
    four.humans == 4 and hard.difficulty == 3 and easy.difficulty == 1
    and update(four, 1, "u") == m and update(easy, 1, "v") == four
    and !cpu(update(four, 1, "x")) and restore(snapshot(hard)) == hard
    and List.len(update(easy, 1, "b").turns) == 1
}

expect {
    base = init(0)
    fresh = init(1)
    restore("junk") == base and restore("Q101040299") == base
    and restore("Q101010400") == base and restore("Q101050200") == base
    and restore("Q101000200") == base and restore("Q101010000") == base
    and restore("XX01010200") == base and restore("${snapshot(fresh)}99") == base
    and restore("${snapshot(fresh)}0") == base and restore(snapshot(fresh)) == fresh
}

expect {
    start = init(6)
    last = List.fold(List.repeat("", 49), start, |m, _| update(m, 1, if cpu(m) { "c" } else { "b" }))
    !playing(last) and !cpu(last) and restore(snapshot(last)) == last
    and restore("${snapshot(last)}00") == init(0)
    and update(last, 1, "x") == last and update(last, 1, "reset") == start
    and Str.contains(view(last), "another match") and Str.contains(records(last), last.outcome)
}
