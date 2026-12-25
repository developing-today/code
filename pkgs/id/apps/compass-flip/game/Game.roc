# Compass Flip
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

# Quarter-turn symmetry around the unclaimed center.
opening : List(U64)
opening = [
    0,0,0,0,0,0,0,
    0,3,0,4,0,4,0,
    0,0,1,2,2,0,0,
    0,3,1,0,3,1,0,
    0,0,4,4,3,0,0,
    0,2,0,2,0,1,0,
    0,0,0,0,0,0,0,
]

directions : List(U64)
directions = [0, 1, 2, 3, 5, 6, 7, 8]

# A gap or the board edge breaks the bracket. All opponents in
# the same ray count together, regardless of their colors.
run : List(U64), U64, U64, U64, U64 -> U64
run = |board, side, i, dir, count| {
    next = step(i, dir)
    stone = at(board, next)
    if stone == 0 { 0 }
    else if stone == side { count }
    else { run(board, side, next, dir, count + 1) }
}

legal : List(U64), U64 -> List(U64)
legal = |board, side| {
    positions = List.map_with_index(board, |_stone, i| i)
    List.keep_if(positions, |i| at(board, i) == 0 and List.any(directions, |dir| run(board, side, i, dir, 0) > 0))
}

collect : List(U64), U64, U64, U64 -> List(U64)
collect = |cells, i, dir, count|
    if count == 0 { cells }
    else {
        next = step(i, dir)
        collect(List.append(cells, next), next, dir, count - 1)
    }

apply_move : List(U64), U64, U64 -> List(U64)
apply_move = |board, side, move| {
    flips = List.fold(directions, [move], |cells, dir|
        collect(cells, move, dir, run(board, side, move, dir, 0)))
    List.map_with_index(board, |stone, i| if List.any(flips, |j| j == i) { side } else { stone })
}

score : Model, U64 -> U64
score = |m, side| List.len(List.keep_if(m.board, |stone| stone == side))

winner : Model -> Str
winner = |m| {
    best = List.fold(seats, 0, |n, side| {
        count = score(m, side)
        if count > n { count } else { n }
    })
    tied = List.keep_if(seats, |side| score(m, side) == best)
    if List.len(tied) == 1 { "p${at(tied, 0).to_str()}" } else { "draw" }
}

finish_turn : Model, U64 -> Model
finish_turn = |m, _move| seek(m, m.seat % 4 + 1, 4)

# A corner never changes hands. Hard favors stable edges and
# discounts neighbors that put an empty corner within reach.
rate : List(U64), U64, U64, U64 -> U64
rate = |board, side, move, level| {
    flips = List.fold(directions, 0, |n, dir| n + run(board, side, move, dir, 0))
    col = move % 7
    row = move / 7
    edge_x = col == 0 or col == 6
    edge_y = row == 0 or row == 6
    corner_x = if col < 2 { 0 } else { 6 }
    corner_y = if row < 2 { 0 } else { 6 }
    near = (col < 2 or col > 4) and (row < 2 or row > 4)
    if level == 2 { flips }
    else if edge_x and edge_y { 200 + flips }
    else if near and at(board, corner_y * 7 + corner_x) == 0 { flips }
    else if edge_x or edge_y { 80 + flips }
    else { 40 + flips }
}

# Skip blocked and eliminated sides. A full pass including the
# original mover is the terminal position.
seek : Model, U64, U64 -> Model
seek = |m, side, remaining|
    if remaining == 0 {
        { ..m, outcome: winner(m) }
    } else {
        choices = legal(m.board, side)
        if List.len(choices) > 0 { { ..m, seat: side, choices: choices } }
        else { seek(m, side % 4 + 1, remaining - 1) }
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

# Undo replays every turn but the last from the same setup, so the
# snapshot tape stays canonical. Hint points the cursor at the move
# the Hard rating likes best; it never plays it for you.
undo_move : Model -> Model
undo_move = |m|
    if List.len(m.turns) == 0 { m }
    else {
        start = { ..init(m.seed), humans: m.humans, difficulty: m.difficulty }
        List.fold(List.take_first(m.turns, List.len(m.turns) - 1), start, commit)
    }

hint_move : Model -> Model
hint_move = |m|
    if !playing(m) or List.len(m.choices) == 0 { m }
    else {
        order = List.map_with_index(m.choices, |_move, i| i)
        best = List.fold(order, { index: 0, rating: 0 }, |acc, i| {
            value = rate(m.board, m.seat, at(m.choices, i), 3)
            if value > acc.rating { { index: i, rating: value } } else { acc }
        })
        { ..m, cursor: best.index }
    }

flips_at : Model -> U64
flips_at = |m|
    if playing(m) { List.fold(directions, 0, |n, dir| n + run(m.board, m.seat, at(m.choices, m.cursor), dir, 0)) }
    else { 0 }

update : Model, U64, Str -> Model
update = |m, pid, key|
    if pid == 0 { m }
    else if key == "reset" { { ..init(m.seed), humans: m.humans, difficulty: m.difficulty } }
    else if key == "next" and !playing(m) { { ..init(m.seed + 1), humans: m.humans, difficulty: m.difficulty } }
    else if key == "undo" or key == "z" { undo_move(m) }
    else if !playing(m) { m }
    else if (key == "u" or key == "humans") and List.len(m.turns) == 0 { { ..m, humans: m.humans % 4 + 1 } }
    else if (key == "v" or key == "level") and List.len(m.turns) == 0 { { ..m, difficulty: m.difficulty % 3 + 1 } }
    else if key == "hint" or key == "h" { hint_move(m) }
    else if cpu(m) { if key == "c" or key == "cpu" { auto_play(m) } else { m } }
    else if key == "b" or key == "auto" { auto_play(m) }
    else if key == "x" or key == "play" or key == "enter" or key == "space" { commit(m, m.cursor) }
    else if key == "a" or key == "left" or key == "<" { { ..m, cursor: (m.cursor + List.len(m.choices) - 1) % List.len(m.choices) } }
    else if key == "d" or key == "right" or key == ">" or key == "next" { { ..m, cursor: (m.cursor + 1) % List.len(m.choices) } }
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
    help = if !playing(m) { "[Next] new match  [Undo] take back  [Reset] another match" }
        else if cpu(m) { "[Cpu] computer move  [Hint] [Undo]" }
        else { "[<] [>] choose  [Play]  [Hint]  [Auto]  [Undo]  flips ${flips_at(m).to_str()}" }
    hint = if List.len(m.turns) == 0 { "U humans   V level\n" } else { "" }
    "COMPASS FLIP   ${status(m)}\n${setup}${grid}\n${scores}\nBracket rivals. Most discs wins.\n${hint}${help}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

records : Model -> Str
records = |m| {
    next_cpu = if cpu(m) { "true" } else { "false" }
    points = List.fold(seats, "", |s, side| "${s}\"p${side.to_str()}\":${score(m, side).to_str()},")
    summary = "Compass Flip / ${status(m)} / ${List.len(m.turns).to_str()} moves"
    result = "{\"app_id\":\"compass-flip\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score(m, 1).to_str()},\"outcome\":\"${m.outcome}\",\"summary\":\"${summary}\"}"
    "{${points}\"score\":${score(m, 1).to_str()},\"turns\":${List.len(m.turns).to_str()},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${next_cpu},\"app_result\":${result}}"
}

snapshot : Model -> Str
snapshot = |m| {
    header = "F1${RocText.zero_pad(m.seed, 2)}${RocText.zero_pad(m.humans, 2)}${RocText.zero_pad(m.difficulty, 2)}${RocText.zero_pad(m.cursor, 2)}"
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
    if size < 10 or size > 76 or size % 2 != 0 {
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

# Top file A B C . brackets two different opponents. The other
# ray D A is enclosed by the same move and must flip too.
expect {
    board = [
        1,2,3,0,4,1,0,
        0,0,0,0,0,0,0,
        0,0,0,0,0,0,0,
        0,0,0,0,0,0,0,
        0,0,0,0,0,0,0,
        0,0,0,0,0,0,0,
        0,0,0,0,0,0,0,
    ]
    changed = apply_move(board, 1, 3)
    run(board, 1, 3, 3, 0) == 2 and run(board, 1, 3, 5, 0) == 1
    and run(board, 1, 6, 3, 0) == 0 and legal(board, 1) == [3]
    and List.len(List.keep_if(changed, |n| n == 1)) == 6
    and rate(board, 1, 3, 2) == 3 and rate(board, 1, 3, 3) == 83
    and step(6, 5) == 49 and step(7, 3) == 49
}

# No side can play on a monochrome board even when spaces remain.
expect {
    m = init(0)
    locked = { ..m, board: List.repeat(4, 49), choices: [] }
    tied = { ..m, board: List.repeat(0, 49), choices: [] }
    winner(m) == "draw" and score(m, 1) == 4
    and finish_turn(locked, 0).outcome == "p4" and finish_turn(tied, 0).outcome == "draw"
    and List.all(seats, |side| List.len(legal(opening, side)) > 0)
    and source(0) == 49 and destination(4, 1) == 4
}

# Opening conservation: each move fills one cell while flipping at
# least one disc. Only the moving color can gain territory.
expect {
    m = init(42)
    List.all(m.choices, |move| {
        after = { ..m, board: apply_move(opening, 1, move) }
        score(after, 1) >= 6 and score(after, 2) <= 4 and score(after, 3) <= 4
        and score(after, 4) <= 4 and score(after, 0) == 32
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
    restore("junk") == base and restore("F101040299") == base
    and restore("F101010400") == base and restore("F101050200") == base
    and restore("F101000200") == base and restore("F101010000") == base
    and restore("XX01010200") == base and restore("${snapshot(fresh)}99") == base
    and restore("${snapshot(fresh)}0") == base and restore(snapshot(fresh)) == fresh
}

expect {
    start = init(6)
    last = List.fold(List.repeat("", 33), start, |m, _| update(m, 1, if cpu(m) { "c" } else { "b" }))
    !playing(last) and !cpu(last) and restore(snapshot(last)) == last
    and restore("${snapshot(last)}00") == init(0)
    and update(last, 1, "x") == last and update(last, 1, "reset") == start
    and Str.contains(view(last), "another match") and Str.contains(records(last), last.outcome)
}

# Lane SF: hint/undo/next/buttons/aliases.
expect {
    start = init(6)
    a = update(start, 1, "x")
    b = update(a, 1, "c")
    hinted = update(start, 1, "hint")
    last = List.fold(List.repeat("", 33), start, |m, _| update(m, 1, if cpu(m) { "c" } else { "b" }))
    undo_move(b) == a and update(b, 1, "undo") == a
    and flips_at(hinted) >= flips_at(start)
    and update(start, 1, "right").cursor == 1 and update(start, 1, "left").cursor + 1 == List.len(start.choices)
    and update(last, 1, "next").seed == 7 and List.len(update(last, 1, "next").turns) == 0
    and Str.contains(view(start), "[Play]") and Str.contains(view(last), "[Next]")
}
