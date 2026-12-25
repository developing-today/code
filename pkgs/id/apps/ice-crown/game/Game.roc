# Ice Crown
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
    else if side == 3 { "C" } else if side == 4 { "D" } else if side > 4 { "#" } else { "." }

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

opening : List(U64)
opening = [
    1,0,0,0,0,0,2,
    0,0,0,0,0,0,0,
    0,0,0,0,0,0,0,
    0,0,0,0,0,0,0,
    0,0,0,0,0,0,0,
    0,0,0,0,0,0,0,
    4,0,0,0,0,0,3,
]

directions : List(U64)
directions = [0, 1, 2, 3, 5, 6, 7, 8]

source : U64 -> U64
source = |move| move / 9

clear : List(U64), U64 -> Bool
clear = |board, i| i < 49 and at(board, i) == 0

legal : List(U64), U64 -> List(U64)
legal = |board, side| {
    positions = List.map_with_index(board, |_stone, i| i)
    origin = List.fold(positions, 49, |acc, i| if at(board, i) == side { i } else { acc })
    if origin == 49 { [] }
    else {
        available = List.keep_if(directions, |dir| clear(board, step(origin, dir)))
        List.map(available, |dir| origin * 9 + dir)
    }
}

# A straight slide continues until the first obstacle. Every
# vacated square keeps its owner for the distance scoreboard.
stop : List(U64), U64, U64 -> U64
stop = |board, i, dir| {
    next = step(i, dir)
    if clear(board, next) { stop(board, next, dir) } else { i }
}

destination : List(U64), U64 -> U64
destination = |board, move| stop(board, source(move), move % 9)

skate : List(U64), U64, U64, U64 -> List(U64)
skate = |board, side, i, dir| {
    next = step(i, dir)
    more = clear(board, next)
    value = if more { side + 4 } else { side }
    changed = match List.set(board, i, value) {
        Ok(cells) => cells
        Err(_) => board
    }
    if more { skate(changed, side, next, dir) } else { changed }
}

apply_move : List(U64), U64, U64 -> List(U64)
apply_move = |board, side, move| skate(board, side, source(move), move % 9)

distance : List(U64), U64 -> U64
distance = |board, side| List.len(List.keep_if(board, |v| v == side + 4))

score : Model, U64 -> U64
score = |m, side| {
    prize = if m.outcome == "p${side.to_str()}" { 50 } else { 0 }
    distance(m.board, side) + prize
}

# A trapped skater never recovers, because vacated ice is gone.
# If everyone else is trapped, the last skater to move wins.
seek : Model, U64, U64 -> Model
seek = |m, side, left|
    if left == 0 {
        { ..m, outcome: "p${m.seat.to_str()}" }
    } else {
        choices = legal(m.board, side)
        if List.len(choices) > 0 { { ..m, seat: side, choices: choices } }
        else { seek(m, side % 4 + 1, left - 1) }
    }

finish_turn : Model, U64 -> Model
finish_turn = |m, _move| seek(m, m.seat % 4 + 1, 3)

# Prefer future exits. Hard also values shutting rivals in
# and recognizes the winning slide even if it leaves no exits.
rate : List(U64), U64, U64, U64 -> U64
rate = |board, side, move, level| {
    next = apply_move(board, side, move)
    exits = List.len(legal(next, side))
    gain = distance(next, side) - distance(board, side)
    if level == 2 { exits * 8 + gain }
    else {
        replies = List.fold(seats, 0, |n, other|
            if other == side { n } else { n + List.len(legal(next, other)) })
        if replies == 0 { 500 + gain }
        else if exits == 0 { gain }
        else { 48 + exits * 10 + gain - replies * 2 }
    }
}

playing : Model -> Bool
playing = |m| m.outcome == "in_progress"

cpu : Model -> Bool
cpu = |m| playing(m) and m.seat > m.humans

# Store the index in a stable legal-move list. Replaying cannot move
# through a fallen square, leap a skater or bypass a forced pass.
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

## Fast-forward every CPU seat until a human is to play or the match ends,
## so solo play is one press per round instead of one per CPU skater.
cpu_round : Model, U64 -> Model
cpu_round = |m, left|
    if left == 0 or !cpu(m) { m } else { cpu_round(auto_play(m), left - 1) }

## Undo one committed turn by replaying the rest; snapshot format unchanged.
undo : Model -> Model
undo = |m|
    if List.len(m.turns) == 0 { m }
    else {
        start = { ..init(m.seed), humans: m.humans, difficulty: m.difficulty }
        List.fold(List.drop_last(m.turns, 1), start, commit)
    }

dir_name : U64 -> Str
dir_name = |move|
    match move % 9 {
        0 => "NW"
        1 => "N"
        2 => "NE"
        3 => "W"
        5 => "E"
        6 => "SW"
        7 => "S"
        _ => "SE"
    }

update : Model, U64, Str -> Model
update = |m, pid, key|
    if pid == 0 { m }
    else if key == "reset" { init(m.seed) }
    else if key == "z" or key == "undo" { undo(m) }
    else if !playing(m) { m }
    else if key == "u" and List.len(m.turns) == 0 { { ..m, humans: m.humans % 4 + 1 } }
    else if key == "v" and List.len(m.turns) == 0 { { ..m, difficulty: m.difficulty % 3 + 1 } }
    else if cpu(m) { if key == "c" or key == "f" or key == "enter" or key == "space" { cpu_round(m, 45) } else { m } }
    else if key == "b" { auto_play(m) }
    else if key == "x" or key == "enter" or key == "space" { commit(m, m.cursor) }
    else if key == "a" or key == "left" { { ..m, cursor: (m.cursor + List.len(m.choices) - 1) % List.len(m.choices) } }
    else if key == "d" or key == "right" { { ..m, cursor: (m.cursor + 1) % List.len(m.choices) } }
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
            if playing(m) and destination(m.board, move) == i { "${s}[${symbol}]" }
            else if playing(m) and source(move) == i { "${s}(${symbol})" }
            else { "${s} ${symbol} " }
        })
        "${acc}\n${cells}"
    })
    scores = List.fold(seats, "", |s, side| "${s}${mark(side)} ${score(m, side).to_str()}  ")
    help = if !playing(m) { "reset for another match" }
        else if cpu(m) { "[CPU] C/F play all CPU seats   [Undo] Z" }
        else { "[<][>] A/D choose (${dir_name(move)})   [PLAY] X/Enter   B auto   [Undo] Z${if List.len(m.choices) == 1 { "   FORCED — only one slide left!" } else { "" }}" }
    hint = if List.len(m.turns) == 0 { "U humans   V level\n" } else { "" }
    "ICE CROWN   ${status(m)}\n${setup}${grid}\n${scores}\nLast skater moving wins.\n${hint}${help}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

records : Model -> Str
records = |m| {
    next_cpu = if cpu(m) { "true" } else { "false" }
    points = List.fold(seats, "", |s, side| "${s}\"p${side.to_str()}\":${score(m, side).to_str()},")
    summary = "Ice Crown / ${status(m)} / ${List.len(m.turns).to_str()} moves"
    result = "{\"app_id\":\"ice-crown\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score(m, 1).to_str()},\"outcome\":\"${m.outcome}\",\"summary\":\"${summary}\"}"
    "{${points}\"score\":${score(m, 1).to_str()},\"turns\":${List.len(m.turns).to_str()},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${next_cpu},\"app_result\":${result}}"
}

snapshot : Model -> Str
snapshot = |m| {
    header = "I1${RocText.zero_pad(m.seed, 2)}${RocText.zero_pad(m.humans, 2)}${RocText.zero_pad(m.difficulty, 2)}${RocText.zero_pad(m.cursor, 2)}"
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
    if size < 10 or size > 100 or size % 2 != 0 {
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

# A starts in the northwest. East stops before B, southeast
# before C. Every square traversed scores once.
expect {
    m = init(0)
    after = commit(m, 0)
    diagonal = commit(m, 2)
    m.choices == [5, 7, 8] and destination(opening, 5) == 5
    and destination(opening, 8) == 40 and !clear(opening, 49)
    and at(after.board, 5) == 1 and at(after.board, 6) == 2 and after.seat == 2
    and score(after, 1) == 5 and score(diagonal, 1) == 5
    and mark(at(diagonal.board, 32)) == "#" and at(diagonal.board, 40) == 1
    and List.len(legal(after.board, 2)) == 2 and source(at(after.choices, 0)) == 6
}

# Closing the only open square ends the match even though A
# is also trapped. Opening a second exit lets C play before A.
expect {
    m = init(0)
    trap = List.map_with_index(opening, |v, i| if v == 0 and i != 1 { 5 } else { v })
    trapped = { ..m, board: trap, choices: legal(trap, 1) }
    won = commit(trapped, 0)
    other = List.map_with_index(trap, |v, i| if i == 47 { 0 } else { v })
    passed = commit({ ..trapped, board: other }, 0)
    won.outcome == "p1" and score(won, 1) == 95 and rate(trap, 1, 5, 3) == 501
    and passed.seat == 3 and List.len(passed.choices) == 1
    and commit(passed, 0).outcome == "p3"
}

# For every opening direction, conservation of the 49 cells
# leaves four skaters and exactly one trail tile per scored step.
expect {
    List.all(seats, |side| {
        moves = legal(opening, side)
        List.len(moves) == 3 and List.all(moves, |move| {
            after = apply_move(opening, side, move)
            List.len(List.keep_if(after, |v| v == 0)) == 40
            and List.all(seats, |other| List.len(List.keep_if(after, |v| v == other)) == 1)
            and distance(after, side) == 5 and at(after, destination(opening, move)) == side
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
    and cpu(a) and Str.contains(records(a), "\"cpu\":true") and List.len(b.turns) == 4 and !cpu(b)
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
    restore("junk") == base and restore("I101040299") == base
    and restore("I101010400") == base and restore("I101050200") == base
    and restore("I101000200") == base and restore("I101010000") == base
    and restore("XX01010200") == base and restore("${snapshot(fresh)}99") == base
    and restore("${snapshot(fresh)}0") == base and restore(snapshot(fresh)) == fresh
}

expect {
    start = init(6)
    last = List.fold(List.repeat("", 45), start, |m, _| update(m, 1, if cpu(m) { "c" } else { "b" }))
    !playing(last) and !cpu(last) and restore(snapshot(last)) == last
    and restore("${snapshot(last)}00") == init(0)
    and update(last, 1, "x") == last and update(last, 1, "reset") == start
    and Str.contains(view(last), "another match") and Str.contains(records(last), last.outcome)
}

# CPU fast-forward + undo + arrow/enter controls (lane RG oracle).
expect {
    start = init(0)
    mine = update(start, 1, "enter")
    round_done = update(mine, 1, "f")
    List.len(mine.turns) == 1 and cpu(mine)
        and (List.len(round_done.turns) == 4 or !playing(round_done))
        and !cpu(round_done)
        and update(round_done, 1, "z").turns == List.drop_last(round_done.turns, 1)
        and restore(snapshot(round_done)) == round_done
        and update(start, 1, "right").cursor == 1
        and Str.contains(view(start), "[PLAY]")
}
