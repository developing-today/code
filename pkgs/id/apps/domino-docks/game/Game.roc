# Domino Docks
import lib.RocText


Model : {
    board : List(U64), choices : List(U64), turns : List(U64),
    cursor : U64, seat : U64, humans : U64, difficulty : U64,
    seed : U64, outcome : Str, totals : List(U64),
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
    else if side == 3 { "C" } else if side == 4 { "D" } else { (side - 4).to_str() }

init : U64 -> Model
init = |seed| {
    board: opening(seed % 100), choices: legal(opening(seed % 100)), turns: [], totals: [0, 0, 0, 0],
    cursor: 0, seat: 1, humans: 1, difficulty: 2,
    seed: seed % 100, outcome: "in_progress",
}

# Values 1..4 identify claimed cargo owners. Values 5..8 are the
# four unclaimed colors, printed as their face values 1..4.
opening : U64 -> List(U64)
opening = |seed| {
    labels = [
        1,1,2,3,4,4,2,
        3,4,1,1,2,2,3,
        2,3,4,4,1,3,4,
        4,2,2,3,3,1,4,
        1,2,4,2,1,1,3,
        2,2,1,3,4,2,2,
        3,1,1,2,3,4,1,
    ]
    List.map_with_index(labels, |_value, i| {
        j = (i + seed * 13) % 49
        5 + (at(labels, j) + 3 + seed / 7) % 4
    })
}

# Enumerate right and down pairs only. Thus the two orientations
# are unique and no domino spans a row break.
source : U64 -> U64
source = |move| move / 2

destination : U64 -> U64
destination = |move| if move % 2 == 0 { source(move) + 1 } else { source(move) + 7 }

legal : List(U64) -> List(U64)
legal = |board| {
    positions = List.map_with_index(board, |_tile, i| i)
    List.fold(positions, [], |moves, i| {
        if at(board, i) <= 4 { moves }
        else {
            across = if i % 7 < 6 and at(board, i + 1) > 4 {
                List.append(moves, i * 2)
            } else { moves }
            if i < 42 and at(board, i + 7) > 4 { List.append(across, i * 2 + 1) }
            else { across }
        }
    })
}

reward : List(U64), U64 -> U64
reward = |board, move| {
    first = at(board, source(move))
    second = at(board, destination(move))
    bonus = if first == second { 4 } else { 0 }
    first + second + bonus - 8
}

apply_move : List(U64), U64, U64 -> List(U64)
apply_move = |board, side, move|
    List.map_with_index(board, |cell, i|
        if i == source(move) or i == destination(move) { side } else { cell })

score : Model, U64 -> U64
score = |m, side| at(m.totals, side - 1)

winner : Model -> Str
winner = |m| {
    high = List.fold(m.totals, 0, |best, n| if n > best { n } else { best })
    top = List.keep_if(seats, |side| score(m, side) == high)
    if List.len(top) == 1 { "p${at(top, 0).to_str()}" } else { "draw" }
}

finish_turn : Model, U64 -> Model
finish_turn = |m, _move| {
    remaining = legal(m.board)
    if List.len(remaining) == 0 { { ..m, outcome: winner(m) } }
    else { { ..m, seat: m.seat % 4 + 1, choices: remaining } }
}

# Normal takes the highest immediate return. Hard also subtracts
# the value of the best remaining domino available to the next seat.
rate : List(U64), U64, U64, U64 -> U64
rate = |board, side, move, level| {
    gain = reward(board, move)
    if level == 2 { gain }
    else {
        next = apply_move(board, side, move)
        reply = List.fold(legal(next), 0, |best, choice| {
            value = reward(next, choice)
            if value > best { value } else { best }
        })
        12 + gain * 2 - reply
    }
}

playing : Model -> Bool
playing = |m| m.outcome == "in_progress"

cpu : Model -> Bool
cpu = |m| playing(m) and m.seat > m.humans

# Store the index in a stable legal-move list. Replaying cannot move
# onto a claimed square or award points twice for one dock.
commit : Model, U64 -> Model
commit = |m, i|
    if !playing(m) or i >= List.len(m.choices) {
        m
    } else {
        move = at(m.choices, i)
        board = apply_move(m.board, m.seat, move)
        gain = reward(m.board, move)
        totals = List.map_with_index(m.totals, |n, pos| if pos + 1 == m.seat { n + gain } else { n })
        turns = List.append(m.turns, i)
        landed = { ..m, board: board, cursor: 0, turns: turns, choices: [], totals: totals }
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

# Word/button aliases canonicalise to the tape keys, so the default
# button deck, text box and terminal drive the same moves as WASD/X.
normalize : Str -> Str
normalize = |key|
    if key == "left" { "a" } else if key == "right" { "d" }
    else if key == "up" { "w" } else if key == "down" { "s" }
    else if key == "play" or key == "enter" or key == "space" { "x" }
    else if key == "auto" { "b" } else if key == "cpu" { "c" }
    else if key == "humans" { "u" } else if key == "level" { "v" }
    else if key == "hint" { "h" } else if key == "next" { "n" }
    else { key }

update : Model, U64, Str -> Model
update = |m, pid, key| step(m, pid, normalize(key))

step : Model, U64, Str -> Model
step = |m, pid, key|
    if pid == 0 { m }
    else if key == "reset" { init(m.seed) }
    else if !playing(m) and key == "n" {
        fresh = init(m.seed + 1)
        { ..fresh, humans: m.humans, difficulty: m.difficulty }
    }
    else if !playing(m) { m }
    else if key == "u" and List.len(m.turns) == 0 { { ..m, humans: m.humans % 4 + 1 } }
    else if key == "v" and List.len(m.turns) == 0 { { ..m, difficulty: m.difficulty % 3 + 1 } }
    else if cpu(m) { if key == "c" { auto_play(m) } else { m } }
    else if key == "h" {
        best = List.fold(List.map_with_index(m.choices, |_move, i| i), 0, |acc, i|
            if reward(m.board, at(m.choices, i)) > reward(m.board, at(m.choices, acc)) { i } else { acc })
        { ..m, cursor: best }
    }
    else if key == "b" { auto_play(m) }
    else if key == "x" { commit(m, m.cursor) }
    else if key == "w" { { ..m, cursor: (m.cursor + List.len(m.choices) * 8 - 8) % List.len(m.choices) } }
    else if key == "s" { { ..m, cursor: (m.cursor + 8) % List.len(m.choices) } }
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
            if playing(m) and destination(move) == i { "${s}[${symbol}]" }
            else if playing(m) and source(move) == i { "${s}[${symbol}]" }
            else { "${s} ${symbol} " }
        })
        "${acc}\n${cells}"
    })
    scores = List.fold(seats, "", |s, side| "${s}${mark(side)} ${score(m, side).to_str()}  ")
    help = if !playing(m) { "N next / reset for another match" }
        else if cpu(m) { "C computer move" }
        else { "A/D choose   X play   H hint   B auto" }
    buttons = "[Left] [Right] [Up] [Down] [Play] [Hint] [Auto] [Next]"
    hint = if List.len(m.turns) == 0 { "U humans   V level\n" } else { "" }
    price = if playing(m) { "Cargo +${reward(m.board, move).to_str()}   W/S skip 8" } else { "No pairs left" }
    "DOMINO DOCKS   ${status(m)}\n${setup}${grid}\n${scores}\nEqual cargo pays +4. Richest dock wins.\n${price}\n${hint}${help}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

records : Model -> Str
records = |m| {
    next_cpu = if cpu(m) { "true" } else { "false" }
    points = List.fold(seats, "", |s, side| "${s}\"p${side.to_str()}\":${score(m, side).to_str()},")
    summary = "Domino Docks / ${status(m)} / ${List.len(m.turns).to_str()} moves"
    result = "{\"app_id\":\"domino-docks\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score(m, 1).to_str()},\"outcome\":\"${m.outcome}\",\"summary\":\"${summary}\"}"
    "{${points}\"score\":${score(m, 1).to_str()},\"turns\":${List.len(m.turns).to_str()},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${next_cpu},\"app_result\":${result}}"
}

snapshot : Model -> Str
snapshot = |m| {
    header = "D1${RocText.zero_pad(m.seed, 2)}${RocText.zero_pad(m.humans, 2)}${RocText.zero_pad(m.difficulty, 2)}${RocText.zero_pad(m.cursor, 2)}"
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
    if size < 10 or size > 58 or size % 2 != 0 {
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

# The 7x7 square lattice has 42 horizontal and 42 vertical pairs.
expect {
    m = init(0)
    List.len(m.choices) == 84 and mark(at(m.board, 4)) == "4"
    and List.all(m.choices, |move| {
        i = source(move)
        j = destination(move)
        j < 49 and (j == i + 7 or (j == i + 1 and j / 7 == i / 7))
    })
    and reward(m.board, 0) == 6 and reward(m.board, 1) == 4
    and reward(m.board, 8) == 12 and rate(m.board, 1, 8, 2) == 12
    and rate(m.board, 1, 8, 3) == 24
    and update(m, 1, "w").cursor == 76 and update(update(m, 1, "s"), 1, "w") == m
    and Str.contains(view(m), "[1][1]") and Str.contains(view(m), "Cargo +6")
}

# Greedy reading-order tiling leaves just the southeast corner.
expect {
    m = init(0)
    hot = { ..m, humans: 4 }
    last = List.fold(List.repeat(0, 24), hot, commit)
    List.len(last.turns) == 24 and last.outcome == "p3"
    and last.totals == [42, 28, 46, 33] and at(last.board, 48) == 5
    and List.len(legal(last.board)) == 0 and restore(snapshot(last)) == last
}

# Empty neighbors across the row wrap are not a domino. A tie for
# first is a draw regardless of the other two seats.
expect {
    m = init(0)
    board = List.map_with_index(m.board, |n, i| if i == 6 or i == 7 { n } else { 2 })
    List.len(legal(board)) == 0 and winner({ ..m, totals: [10, 20, 20, 1] }) == "draw"
    and List.all([0, 1, 49, 99], |seed| {
        fresh = init(seed)
        List.all(fresh.choices, |move| {
            moved = apply_move(fresh.board, 4, move)
            List.len(List.keep_if(moved, |n| n == 4)) == 2
        })
    })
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
    restore("junk") == base and restore("D101040299") == base
    and restore("D101010400") == base and restore("D101050200") == base
    and restore("D101000200") == base and restore("D101010000") == base
    and restore("XX01010200") == base and restore("${snapshot(fresh)}99") == base
    and restore("${snapshot(fresh)}0") == base and restore(snapshot(fresh)) == fresh
}

expect {
    start = init(6)
    last = List.fold(List.repeat("", 24), start, |m, _| update(m, 1, if cpu(m) { "c" } else { "b" }))
    !playing(last) and !cpu(last) and restore(snapshot(last)) == last
    and restore("${snapshot(last)}00") == init(0)
    and update(last, 1, "x") == last and update(last, 1, "reset") == start
    and Str.contains(view(last), "another match") and Str.contains(records(last), last.outcome)
}

# Lane SA: word/button aliases, hint jumps to the richest pair, next match.
expect update(init(0), 1, "right") == update(init(0), 1, "d")
    and reward(init(0).board, at(init(0).choices, update(init(0), 1, "hint").cursor)) >= reward(init(0).board, at(init(0).choices, 0))
    and Str.contains(view(init(0)), "[Play] [Hint]")
    and update({ ..init(0), outcome: "p1", humans: 3 }, 1, "next").seed == 1
    and update({ ..init(0), outcome: "p1", humans: 3 }, 1, "next").humans == 3
