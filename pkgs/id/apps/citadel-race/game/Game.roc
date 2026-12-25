# Citadel Race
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

opening : List(U64)
opening = [
    0,0,3,3,3,0,0,
    0,0,0,0,0,0,0,
    2,0,0,0,0,0,4,
    2,0,0,0,0,0,4,
    2,0,0,0,0,0,4,
    0,0,0,0,0,0,0,
    0,0,1,1,1,0,0,
]

# Each origin has three move codes. The middle code is a straight
# push. Screen-left/right or up/down diagonal steps are captures.
source : U64 -> U64
source = |move| move / 3

destination : U64, U64 -> U64
destination = |move, side| {
    action = move % 3
    dir = if side == 1 { action }
        else if side == 2 { 2 + action * 3 }
        else if side == 3 { 6 + action }
        else { action * 3 }
    step(source(move), dir)
}

valid : List(U64), U64, U64 -> Bool
valid = |board, side, move| {
    dst = destination(move, side)
    stone = at(board, dst)
    if dst >= 49 or at(board, source(move)) != side { Bool.False }
    else if move % 3 == 1 { stone == 0 }
    else { stone != 0 and stone != side }
}

legal : List(U64), U64 -> List(U64)
legal = |board, side| {
    positions = List.map_with_index(board, |_stone, i| i)
    origins = List.keep_if(positions, |i| at(board, i) == side)
    List.fold(origins, [], |moves, i|
        List.fold([0, 1, 2], moves, |acc, action| {
            move = i * 3 + action
            if valid(board, side, move) { List.append(acc, move) } else { acc }
        }))
}

apply_move : List(U64), U64, U64 -> List(U64)
apply_move = |board, side, move| {
    dst = destination(move, side)
    List.map_with_index(board, |stone, i|
        if i == source(move) { 0 } else if i == dst { side } else { stone })
}

rank : U64, U64 -> U64
rank = |i, side|
    if side == 1 { 6 - i / 7 }
    else if side == 2 { i % 7 }
    else if side == 3 { i / 7 }
    else { 6 - i % 7 }

# Each surviving pawn is worth its rank (one through seven).
score : Model, U64 -> U64
score = |m, side| {
    values = List.map_with_index(m.board, |stone, i|
        if stone == side { 1 + rank(i, side) } else { 0 })
    bonus = if m.outcome == "p${side.to_str()}" { 50 } else { 0 }
    List.fold(values, bonus, |total, n| total + n)
}

## A full pass ends the match on points: the unique score leader wins,
## a tied lead is a draw. (Was: always "draw", however far ahead a side was.)
winner : Model -> Str
winner = |m| {
    scores = List.map(seats, |side| score(m, side))
    best = List.fold(scores, 0, |acc, n| if n > acc { n } else { acc })
    leaders = List.keep_if(seats, |side| score(m, side) == best)
    if List.len(leaders) == 1 { "p${(at(leaders, 0)).to_str()}" } else { "draw" }
}

finish_turn : Model, U64 -> Model
finish_turn = |m, move| {
    goal = rank(destination(move, m.seat), m.seat) == 6
    rival = List.any(m.board, |stone| stone != 0 and stone != m.seat)
    if goal or !rival { { ..m, outcome: "p${m.seat.to_str()}" } }
    else { seek(m, m.seat % 4 + 1, 4) }
}

# Hard looks at every rival's possible reply and avoids losing a
# runner or conceding a finish. It also recognizes a final capture.
danger : List(U64), U64, U64 -> Bool
danger = |board, side, dst|
    List.any(seats, |other|
        other != side and List.any(legal(board, other), |reply| {
            target = destination(reply, other)
            target == dst or rank(target, other) == 6
        }))

rate : List(U64), U64, U64, U64 -> U64
rate = |board, side, move, level| {
    dst = destination(move, side)
    progress = rank(dst, side)
    capture = if move % 3 == 1 { 0 } else { 10 }
    value = progress + capture
    if progress == 6 { 200 }
    else if level == 2 { value }
    else {
        next = apply_move(board, side, move)
        if !List.any(next, |stone| stone != 0 and stone != side) { 200 }
        else if danger(next, side, dst) { value }
        else { 40 + value }
    }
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

## Replay the first n turns from the same setup (snapshot format unchanged).
replay_to : Model, U64 -> Model
replay_to = |m, n| {
    fresh = { ..init(m.seed), humans: m.humans, difficulty: m.difficulty }
    List.fold(List.take_first(m.turns, n), fresh, commit)
}

## Undo back to the last human decision: drop the human move and every
## CPU reply after it, so it is a human seat to move again.
undo : Model -> Model
undo = |m| undo_from(m, List.len(m.turns))

undo_from : Model, U64 -> Model
undo_from = |m, n|
    if n == 0 { m }
    else {
        candidate = replay_to(m, n - 1)
        if cpu(candidate) and n > 1 { undo_from(m, n - 1) } else { candidate }
    }

## Play every CPU seat in a row until a human is to move or the match ends.
cpu_all : Model -> Model
cpu_all = |m| List.fold(List.repeat("", 61), m, |acc, _| if cpu(acc) { auto_play(acc) } else { acc })

## Arrows, words and the button row land on the same keys as A/D/X/B/C.
canon : Str -> Str
canon = |key|
    if key == "left" { "a" } else if key == "right" { "d" }
    else if key == "play" or key == "enter" or key == "space" { "x" }
    else if key == "auto" { "b" } else if key == "cpu" { "c" }
    else if key == "cpu-all" { "f" } else if key == "undo" { "z" } else { key }

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    key = canon(raw)
    if pid == 0 { m }
    else if key == "reset" { { ..init(m.seed), humans: m.humans, difficulty: m.difficulty } }
    else if key == "next" and !playing(m) { { ..init(m.seed + 1), humans: m.humans, difficulty: m.difficulty } }
    else if key == "z" { undo(m) }
    else if !playing(m) { m }
    else if key == "u" and List.len(m.turns) == 0 { { ..m, humans: m.humans % 4 + 1 } }
    else if key == "v" and List.len(m.turns) == 0 { { ..m, difficulty: m.difficulty % 3 + 1 } }
    else if cpu(m) { if key == "c" { auto_play(m) } else if key == "f" { cpu_all(m) } else { m } }
    else if key == "b" { auto_play(m) }
    else if key == "x" { commit(m, m.cursor) }
    else if key == "a" { { ..m, cursor: (m.cursor + List.len(m.choices) - 1) % List.len(m.choices) } }
    else if key == "d" { { ..m, cursor: (m.cursor + 1) % List.len(m.choices) } }
    else { m }
}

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
    help = if !playing(m) { "[Next] new match   [Reset] rematch   Z undo" }
        else if cpu(m) { "C computer move   F all CPU   Z undo" }
        else { "A/D or arrows choose   X/Enter play   B auto   Z undo" }
    hint = if List.len(m.turns) == 0 { "U humans   V level\n" } else { "" }
    "CITADEL RACE   ${status(m)}\n${setup}${grid}\n${scores}\nA up  B right  C down  D left\n() to []  Take diagonally.\n[<][>] [Play] [Auto] [CPU] [Undo]\n${hint}${help}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

records : Model -> Str
records = |m| {
    next_cpu = if cpu(m) { "true" } else { "false" }
    points = List.fold(seats, "", |s, side| "${s}\"p${side.to_str()}\":${score(m, side).to_str()},")
    summary = "Citadel Race / ${status(m)} / ${List.len(m.turns).to_str()} moves"
    result = "{\"app_id\":\"citadel-race\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score(m, 1).to_str()},\"outcome\":\"${m.outcome}\",\"summary\":\"${summary}\"}"
    "{${points}\"score\":${score(m, 1).to_str()},\"turns\":${List.len(m.turns).to_str()},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${next_cpu},\"app_result\":${result}}"
}

snapshot : Model -> Str
snapshot = |m| {
    header = "R1${RocText.zero_pad(m.seed, 2)}${RocText.zero_pad(m.humans, 2)}${RocText.zero_pad(m.difficulty, 2)}${RocText.zero_pad(m.cursor, 2)}"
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
    if size < 10 or size > 132 or size % 2 != 0 {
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

# Rotational symmetry and board boundaries. No pawn can step
# sideways or advance diagonally without a capture.
expect {
    List.all(seats, |side| {
        moves = legal(opening, side)
        List.len(moves) == 3 and List.all(moves, |move|
            move % 3 == 1 and rank(source(move), side) == 0 and rank(destination(move, side), side) == 1)
    })
    and destination(3 * 7, 1) == 49 and destination(3 * 13 + 2, 1) == 49
    and !valid(opening, 1, 3 * 44) and !valid(opening, 3, 3 * 44 + 1)
}

# A at 24 is locked straight ahead and can take B at 16 but not
# its own pawn at 18. The last enemy captured ends the match.
expect {
    board = [
        0,0,0,0,0,0,0,
        0,0,0,0,0,0,0,
        0,0,2,1,1,0,0,
        0,0,0,1,0,0,0,
        0,0,0,0,0,0,0,
        0,0,0,0,0,0,0,
        0,0,0,0,0,0,0,
    ]
    m = init(0)
    next = apply_move(board, 1, 72)
    won = finish_turn({ ..m, board: next }, 72)
    valid(board, 1, 72) and !valid(board, 1, 73) and !valid(board, 1, 74)
    and at(next, 16) == 1 and at(next, 24) == 0 and won.outcome == "p1"
    and score(won, 1) == 65 and rate(board, 1, 72, 3) == 200
    and rate(board, 1, 72, 2) == 14 and danger(board, 1, 24)
}

# A reaches rank seven while C is still alive. A lone blocked pawn
# produces a complete pass, decided on points (A leads, so A wins).
expect {
    m = init(0)
    board = [
        0,0,0,0,0,0,0,
        0,1,0,0,0,0,0,
        0,0,0,3,0,0,0,
        0,0,0,1,0,0,0,
        0,0,0,0,0,0,0,
        0,0,0,0,0,0,0,
        0,0,0,0,0,0,0,
    ]
    win = commit({ ..m, board: board, choices: legal(board, 1) }, 0)
    locked = List.map_with_index(board, |stone, i| if i == 8 { 0 } else { stone })
    win.outcome == "p1" and at(win.board, 1) == 1
    and seek({ ..m, board: locked, choices: [] }, 2, 4).outcome == "p1"
    and seek(m, 4, 4).seat == 4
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
    restore("junk") == base and restore("R101040299") == base
    and restore("R101010400") == base and restore("R101050200") == base
    and restore("R101000200") == base and restore("R101010000") == base
    and restore("XX01010200") == base and restore("${snapshot(fresh)}99") == base
    and restore("${snapshot(fresh)}0") == base and restore(snapshot(fresh)) == fresh
}

expect {
    start = init(6)
    last = List.fold(List.repeat("", 61), start, |m, _| update(m, 1, if cpu(m) { "c" } else { "b" }))
    !playing(last) and !cpu(last) and restore(snapshot(last)) == last
    and restore("${snapshot(last)}00") == init(0)
    and update(last, 1, "x") == last and update(last, 1, "reset") == start
    and Str.contains(view(last), "new match") and Str.contains(records(last), last.outcome)
}

# A runs the center file. B and D split the northern pawns,
# removing C from the rotation. B clears the goal on turn 16.
expect {
    m = init(0)
    hot = { ..m, humans: 4 }
    before = List.fold([1,0,0,0,0,0,2,0,0], hot, commit)
    capture = commit(before, 0)
    won = List.fold([2,0,2,3,0,0,0,0], capture, commit)
    score(before, 3) == 1 and score(capture, 3) == 0 and capture.seat == 4
    and won.outcome == "p1" and List.len(won.turns) == 18
    and score(won, 1) == 59 and score(won, 2) == 8 and score(won, 4) == 8
    and restore(snapshot(won)) == won
}

## Lane RS: undo returns to the human decision, cpu-all plays out the CPU
## seats, next/reset keep the setup, tied pass is a draw.
expect {
    start = init(0)
    moved = update(start, 1, "x")
    undone = update(moved, 1, "undo")
    undone == start and update(start, 1, "z") == start
        and !cpu(update(moved, 1, "cpu-all"))
        and List.len(update(moved, 1, "f").turns) == 4
}
expect {
    m = init(6)
    last = List.fold(List.repeat("", 61), m, |acc, _| update(acc, 1, if cpu(acc) { "c" } else { "b" }))
    nxt = update(last, 1, "next")
    nxt.seed == 7 and nxt.humans == m.humans and nxt.difficulty == m.difficulty and playing(nxt)
        and update(init(0), 1, "right").cursor == 1
        and Str.contains(view(init(0)), "[Play]")
}
