# Quarry Four
# ABI drift audit (2026-12-28T21:06:40Z, base 97bb2e6f403f): exports the
# 8-callback Game.program record (init, update, view, layout, records,
# wants, snapshot, restore) matching pkgs/id/examples/roc-world/platform.roc
# and pkgs/id/examples/roc-world/ABI.md (Plaza guest ABI v1); pure Roc
# game module with zero custom host FFI shims or drift against
# pkgs/id/examples/roc-web-wasm/ABI.md or pkgs/id/examples/roc-stdio/platform.roc. (Refs #20792, Refs #20785)
import lib.RocText
import primitives.Cohort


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

# Rotate the starting candidate to break ties reproducibly, then
# take the best-rated legal move at the given level. Callers guard
# that choices is non-empty (true while a match is in progress).
best_index : Model, U64 -> U64
best_index = |m, level| {
    count = List.len(m.choices)
    start = (m.seed + List.len(m.turns) * 13 + m.seat * 7) % count
    order = List.map_with_index(m.choices, |_move, i| (start + i) % count)
    best = List.fold(order, { index: start, rating: 0 }, |acc, i| {
        value = rate(m.board, m.seat, at(m.choices, i), level)
        if value > acc.rating { { index: i, rating: value } } else { acc }
    })
    best.index
}

# Easy takes the rotated candidate outright; other levels play the
# best-rated move at their own level.
auto_play : Model -> Model
auto_play = |m| {
    count = List.len(m.choices)
    start = (m.seed + List.len(m.turns) * 13 + m.seat * 7) % count
    if m.difficulty == 1 { commit(m, start) }
    else { commit(m, best_index(m, m.difficulty)) }
}

# Every alias folds to one canonical command before dispatch, so
# hosts may send single keys, capitals or whole words interchangeably.
canonical : Str -> Str
canonical = |key|
    if key == "a" or key == "A" or key == "left" { "left" }
    else if key == "d" or key == "D" or key == "right" { "right" }
    else if key == "x" or key == "X" or key == "play" or key == "drop" or key == "confirm" or key == "enter" { "play" }
    else if key == "b" or key == "B" or key == "auto" { "auto" }
    else if key == "c" or key == "C" or key == "cpu" or key == "advance" { "cpu" }
    else if key == "u" or key == "U" or key == "humans" or key == "players" { "humans" }
    else if key == "v" or key == "V" or key == "level" or key == "difficulty" { "level" }
    else if key == "h" or key == "H" or key == "hint" { "hint" }
    else if key == "z" or key == "Z" or key == "undo" or key == "back" { "undo" }
    else if key == "n" or key == "N" or key == "next" { "next" }
    else if key == "r" or key == "R" or key == "reset" or key == "restart" { "reset" }
    else { key }

# Restart keeps the chosen setup; only the board clears. Next does
# the same with the following seed once a match has finished, plays
# the pending CPU move on a CPU turn, and waits on a human turn.
restart : Model -> Model
restart = |m| { ..init(m.seed), humans: m.humans, difficulty: m.difficulty }

next_match : Model -> Model
next_match = |m|
    if cpu(m) { auto_play(m) }
    else if playing(m) { m }
    else { { ..init(m.seed + 1), humans: m.humans, difficulty: m.difficulty } }

# Undo replays the transcript without its last move, so the result
# is always a canonical, snapshot-restorable position -- including
# taking back the winning drop. No move played means no-op.
undo : Model -> Model
undo = |m|
    if List.len(m.turns) == 0 { m }
    else {
        keep = List.sublist(m.turns, { start: 0, len: List.len(m.turns) - 1 })
        List.fold(keep, restart(m), commit)
    }

update : Model, U64, Str -> Model
update = |m, pid, key| {
    command = canonical(key)
    if pid == 0 { m }
    else if command == "reset" { restart(m) }
    else if command == "next" { next_match(m) }
    else if command == "undo" { undo(m) }
    else if !playing(m) { m }
    else if command == "humans" and List.len(m.turns) == 0 { { ..m, humans: m.humans % 4 + 1 } }
    else if command == "level" and List.len(m.turns) == 0 { { ..m, difficulty: m.difficulty % 3 + 1 } }
    else if cpu(m) { if command == "cpu" { auto_play(m) } else { m } }
    else if command == "hint" { { ..m, cursor: best_index(m, 3) } }
    else if command == "auto" { auto_play(m) }
    else if command == "play" { commit(m, m.cursor) }
    else if command == "left" { { ..m, cursor: (m.cursor + List.len(m.choices) - 1) % List.len(m.choices) } }
    else if command == "right" { { ..m, cursor: (m.cursor + 1) % List.len(m.choices) } }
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

# Live warning: a winning drop for the seat to play outranks the
# warning that a rival wins on the next drop unless blocked.
warning : Model -> Str
warning = |m|
    if !playing(m) { "" }
    else if List.any(m.choices, |move| longest(m.board, m.seat, move) >= 4) {
        "Winning drop available for ${mark(m.seat)}.\n"
    } else if List.any(m.choices, |move| threat(m.board, m.seat, move)) {
        "Warning: a rival can win on the next drop - block it.\n"
    } else { "" }

leader : Model -> Str
leader = |m| {
    best = List.fold(seats, 0, |acc, side| if score(m, side) > acc { score(m, side) } else { acc })
    winners = List.keep_if(seats, |side| score(m, side) == best)
    if List.len(winners) == 1 { "p${at(winners, 0).to_str()}" } else { "tie" }
}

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
    scores = List.fold(seats, "Score ", |s, side| "${s}${mark(side)} ${score(m, side).to_str()}  ")
    tally = "${scores}| ${List.len(m.turns).to_str()} moves, ${(49 - List.len(m.turns)).to_str()} squares left"
    help = if !playing(m) { "[N Next match] [Reset Restart] [Z Undo] - reset for another match" }
        else if cpu(m) { "[C Next CPU] [Z Undo] [Reset Restart]" }
        else { "[A/D Move] [X Drop] [H Hint] [Z Undo] [B Auto]" }
    hint = if List.len(m.turns) == 0 { "U humans   V level\n" } else { "" }
    "QUARRY FOUR   ${status(m)}\n${setup}${grid}\n${tally}\nDrop four in a line to win.\n${warning(m)}${hint}${help}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty == 1 { "easy" } else if m.difficulty == 3 { "hard" } else { "normal" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    next_cpu = if cpu(m) { "true" } else { "false" }
    danger = if playing(m) and List.any(m.choices, |move| threat(m.board, m.seat, move)) { "true" } else { "false" }
    hint_column = if playing(m) and !cpu(m) { at(m.choices, best_index(m, 3)) % 7 + 1 } else { 0 }
    points = List.fold(seats, "", |s, side| "${s}\"p${side.to_str()}\":${score(m, side).to_str()},")
    summary = "Quarry Four / ${status(m)} / ${List.len(m.turns).to_str()} moves"
    result = "{\"app_id\":\"quarry-four\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score(m, 1).to_str()},\"outcome\":\"${m.outcome}\",\"summary\":\"${summary}\"}"
    "{${points}\"score\":${score(m, 1).to_str()},\"turns\":${List.len(m.turns).to_str()},\"moves_left\":${(49 - List.len(m.turns)).to_str()},\"outcome\":\"${m.outcome}\",\"leader\":\"${leader(m)}\",\"hint_column\":${hint_column.to_str()},\"threat\":${danger},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${next_cpu},\"app_result\":${result}}"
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
    and layout(start, 320, 240) == view(start) and Str.starts_with(wants(start), "{")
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

# Hint points at a block, then at the winning drop, without playing
# either. Undo takes back the win and restores a canonical position.
expect {
    hot = { ..init(9), humans: 4 }
    danger = List.fold([0,1,2,3,0,1,2,3,0,1,2], hot, commit)
    hinted = update(danger, 1, "hint")
    winning = commit(danger, 3)
    final = update(update(winning, 1, "h"), 1, "play")
    undone = update(final, 1, "undo")
    danger.seat == 4 and Str.contains(view(danger), "Warning")
    and Str.contains(records(danger), "\"threat\":true")
    and hinted.cursor == 0 and hinted.turns == danger.turns and hinted.board == danger.board
    and Str.contains(view(winning), "Winning drop")
    and update(winning, 1, "H").cursor == 0 and final.outcome == "p1"
    and playing(undone) and undone.seat == 1 and List.len(undone.turns) == 12
    and restore(snapshot(undone)) == undone and update(init(9), 1, "z") == init(9)
}

# Aliases fold to the canonical commands; live score shows in view
# and records; restart keeps the setup, next advances the seed.
expect {
    m = { ..init(9), humans: 4, difficulty: 3 }
    right = update(m, 1, "right")
    played = update(m, 1, "drop")
    finished = List.fold([0,1,2,3,0,1,2,3,0,1,2,3,0], m, commit)
    next = update(finished, 1, "n")
    update(m, 1, "D") == right and update(right, 1, "left") == m
    and update(m, 1, "A").cursor == 6 and List.len(played.turns) == 1
    and Str.contains(view(played), "Score A 1") and Str.contains(view(played), "[H Hint]")
    and Str.contains(records(played), "\"p1\":1")
    and Str.contains(records(played), "\"leader\":\"p1\"")
    and Str.contains(records(played), "\"moves_left\":48")
    and Str.contains(records(played), "\"outcome\":\"in_progress\"")
    and update(played, 1, "next") == played and update(played, 1, "restart") == m
    and finished.outcome == "p1" and update(finished, 1, "reset") == m
    and next.seed == 10 and next.humans == 4 and next.difficulty == 3
    and List.len(next.turns) == 0 and restore(snapshot(next)) == next
}

# A mixed human/CPU match played to completion through word aliases
# round-trips, then next and undo both stay snapshot-canonical.
expect {
    start = { ..init(6), humans: 2, difficulty: 1 }
    last = List.fold(List.repeat("", 49), start, |m, _| update(m, 1, if cpu(m) { "advance" } else { "auto" }))
    next = update(last, 1, "next")
    undone = update(last, 1, "back")
    !playing(last) and restore(snapshot(last)) == last
    and Str.contains(view(last), "[N Next match]")
    and Str.contains(records(last), "\"outcome\":\"${last.outcome}\"")
    and next.seed == 7 and next.humans == 2 and next.difficulty == 1
    and List.len(next.turns) == 0 and restore(snapshot(next)) == next
    and List.len(undone.turns) + 1 == List.len(last.turns)
    and restore(snapshot(undone)) == undone
}

# Oracle: Dynamic Cohort reflects live difficulty changes in records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "v")
    m_easy = update(m_hard, 1, "v")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_norm), "\"score_multiplier_pct\":100")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}
