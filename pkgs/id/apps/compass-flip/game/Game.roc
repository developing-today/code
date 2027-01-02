# Compass Flip
import lib.RocText
import primitives.Cohort


Model : {
    board : List(U64), choices : List(U64), turns : List(U64),
    cursor : U64, seat : U64, humans : U64, difficulty : U64,
    seed : U64, outcome : Str, notice : Str,
    round : U64, hints : U64, undos : U64, autos : U64,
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
    board: rotated(seed % 100), choices: legal(rotated(seed % 100), 1), turns: [],
    cursor: 0, seat: 1, humans: 1, difficulty: 2,
    seed: seed % 100, outcome: "in_progress", notice: "",
    round: 1, hints: 0, undos: 0, autos: 0,
}

# The seed turns the opening by quarter-turns, so Next (seed + 1)
# deals a genuinely different board, not the same one again.
# Rotation preserves disc counts and legality for every seat.
rotated : U64 -> List(U64)
rotated = |seed|
    List.map_with_index(opening, |_stone, i| {
        src = if seed % 4 == 0 { i }
            else if seed % 4 == 1 { (6 - i % 7) * 7 + i / 7 }
            else if seed % 4 == 2 { 48 - i }
            else { (i % 7) * 7 + 6 - i / 7 }
        at(opening, src)
    })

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
        landed = { ..m, board: board, cursor: 0, turns: turns, choices: [], notice: "" }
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
# the Hard rating likes best; it never plays it for you. Both cost:
# every hint, undo and auto-play is an assist worth -2 at grading,
# tallied in the snapshot so undo/restore cannot refund it within
# a match. Undo is refused once the match is decided, so a loss
# cannot be taken back; Next or Reset starts a new match.
best_index : Model -> U64
best_index = |m| {
    order = List.map_with_index(m.choices, |_move, i| i)
    best = List.fold(order, { index: 0, rating: 0 }, |acc, i| {
        value = rate(m.board, m.seat, at(m.choices, i), 3)
        if value > acc.rating { { index: i, rating: value } } else { acc }
    })
    best.index
}

worst_index : Model -> U64
worst_index = |m| {
    order = List.map_with_index(m.choices, |_move, i| i)
    worst = List.fold(order, { index: 0, rating: 999 }, |acc, i| {
        value = rate(m.board, m.seat, at(m.choices, i), 3)
        if value < acc.rating { { index: i, rating: value } } else { acc }
    })
    worst.index
}

assists : Model -> U64
assists = |m| m.hints + m.undos + m.autos

adjusted : Model -> U64
adjusted = |m| {
    discs = score(m, 1)
    cost = assists(m) * 2
    if discs > cost { discs - cost } else { 0 }
}

grade : Model -> Str
grade = |m|
    if playing(m) { "-" }
    else if m.outcome == "p1" and adjusted(m) >= 20 { "S" }
    else if m.outcome == "p1" and adjusted(m) >= 16 { "A" }
    else if m.outcome == "p1" and adjusted(m) >= 12 { "B" }
    else if m.outcome == "p1" or m.outcome == "draw" { "C" }
    else if adjusted(m) >= 10 { "C" }
    else { "D" }

reject : Model, Str -> Model
reject = |m, why| { ..m, notice: why }

undo_move : Model -> Model
undo_move = |m|
    if !playing(m) { reject(m, "Match decided - undo cannot erase the result. Next or Reset.") }
    else if List.len(m.turns) == 0 { reject(m, "Nothing to undo yet.") }
    else {
        start = { ..init(m.seed), humans: m.humans, difficulty: m.difficulty, round: m.round, hints: m.hints, undos: m.undos + 1, autos: m.autos }
        done = List.fold(List.take_first(m.turns, List.len(m.turns) - 1), start, commit)
        { ..done, notice: "Undone. Assist tally ${assists(done).to_str()} (-2 each at grading)." }
    }

hint_move : Model -> Model
hint_move = |m|
    if !playing(m) { reject(m, "Match over - no hint to give. Next or Reset.") }
    else if cpu(m) { reject(m, "CPU ${mark(m.seat)} is thinking - press Cpu, or Undo.") }
    else {
        hinted = { ..m, cursor: best_index(m), hints: m.hints + 1 }
        { ..hinted, notice: "Hint: bracketed move flips ${flips_at(hinted).to_str()}. Assist tally ${assists(hinted).to_str()} (-2 each)." }
    }

flips_at : Model -> U64
flips_at = |m|
    if playing(m) and List.len(m.choices) > 0 { List.fold(directions, 0, |n, dir| n + run(m.board, m.seat, at(m.choices, m.cursor), dir, 0)) }
    else { 0 }

# Canonicalise before the tape: case, surrounding brackets/spaces
# and aliases collapse to one verb, so the button deck, the text
# box and the Quake terminal drive identical commands and a word
# like PLAY never decomposes into per-letter keys.
canonical : Str -> Str
canonical = |key| {
    bytes = List.keep_if(Str.to_utf8(key), |b| b != 32 and b != 91 and b != 93 and b != 45 and b != 95)
    lowered = List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    word = match Str.from_utf8(lowered) { Ok(w) => w, Err(_) => "" }
    if word == "x" or word == "enter" or word == "space" or word == "confirm" { "play" }
    else if word == "a" or word == "prev" or word == "previous" { "left" }
    else if word == "d" { "right" }
    else if word == "h" { "hint" }
    else if word == "z" or word == "takeback" or word == "back" { "undo" }
    else if word == "b" or word == "bot" { "auto" }
    else if word == "c" or word == "computer" { "cpu" }
    else if word == "u" or word == "players" { "humans" }
    else if word == "v" or word == "difficulty" { "level" }
    else if word == "r" or word == "restart" or word == "rematch" { "reset" }
    else if word == "n" or word == "new" { "next" }
    else { word }
}

id_cohort_spec : Model -> Cohort.Spec
id_cohort_spec = |m|
    Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else if m.difficulty == 3 { "hard" } else { "insane" })

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => {
                next_d = if d == "easy" { 1 } else if d == "normal" { 2 } else if d == "hard" { 3 } else { 4 }
                { ..m, difficulty: next_d }
            }
            Err(_) => id_cohort_base_update(m, pid, raw)
        }
    } else {
        id_cohort_base_update(m, pid, raw)
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, pid, key| {
    cmd = canonical(key)
    if pid == 0 { m }
    else if cmd == "help" { reject(m, "Goal: most discs when nobody can bracket. Buttons below are the whole vocabulary; type a label or its key.") }
    else if cmd == "reset" { { ..init(m.seed), humans: m.humans, difficulty: m.difficulty, round: m.round } }
    else if cmd == "next" and !playing(m) {
        level = if m.difficulty < 3 { m.difficulty + 1 } else { 3 }
        { ..init(m.seed + 1), humans: m.humans, difficulty: level, round: m.round + 1 }
    }
    else if cmd == "next" { reject(m, "Next is for after the match - finish this board first.") }
    else if cmd == "undo" { undo_move(m) }
    else if cmd == "hint" { hint_move(m) }
    else if !playing(m) { reject(m, "Match over (${status(m)}). Next for a harder board, Reset to replay this one.") }
    else if cmd == "humans" and List.len(m.turns) == 0 { { ..m, humans: m.humans % 4 + 1, notice: "" } }
    else if cmd == "level" and List.len(m.turns) == 0 { { ..m, difficulty: m.difficulty % 3 + 1, notice: "" } }
    else if cmd == "humans" or cmd == "level" { reject(m, "Setup is locked once the first disc lands - Reset to change it.") }
    else if cpu(m) {
        if cmd == "cpu" { auto_play(m) }
        else { reject(m, "CPU ${mark(m.seat)} to play - press Cpu (or Undo/Reset).") }
    }
    else if cmd == "cpu" { reject(m, "It is ${mark(m.seat)} (human) to play - Play, Auto or Hint.") }
    else if cmd == "auto" { auto_play({ ..m, autos: m.autos + 1 }) }
    else if cmd == "play" { commit(m, m.cursor) }
    else if cmd == "left" or cmd == "<" { { ..m, cursor: (m.cursor + List.len(m.choices) - 1) % List.len(m.choices), notice: "" } }
    else if cmd == "right" or cmd == ">" { { ..m, cursor: (m.cursor + 1) % List.len(m.choices), notice: "" } }
    else { reject(m, "Unknown command \"${key}\" - use a Buttons label (try Help).") }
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

exposes_corner : Model -> Bool
exposes_corner = |m| {
    move = at(m.choices, m.cursor)
    col = move % 7
    row = move / 7
    corner_x = if col < 2 { 0 } else { 6 }
    corner_y = if row < 2 { 0 } else { 6 }
    playing(m) and !cpu(m) and (col < 2 or col > 4) and (row < 2 or row > 4)
        and at(m.board, corner_y * 7 + corner_x) == 0
        and !(col == corner_x and row == corner_y)
}

view : Model -> Str
view = |m| {
    level = if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }
    setup = "Round ${m.round.to_str()}  ${m.humans.to_str()} human + ${(4 - m.humans).to_str()} CPU  ${level}  assists ${assists(m).to_str()} (-2 each)"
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
    buttons = if !playing(m) { "Buttons: [Next] [Reset] [Help]" }
        else if cpu(m) { "Buttons: [Cpu] [Undo] [Reset] [Help]" }
        else if List.len(m.turns) == 0 { "Buttons: [Left] [Right] [Play] [Hint] [Auto] [Humans] [Level] [Reset] [Help]" }
        else { "Buttons: [Left] [Right] [Play] [Hint] [Auto] [Undo] [Reset] [Help]" }
    goal = "GOAL: bracket rival lines (diagonals too) - most discs when nobody can move wins. A is you."
    danger = if exposes_corner(m) { "DANGER: selected move sits by an empty corner - corners never flip back, a rival may take it free!" }
        else { "DANGER: corners never flip back and every bracket flips at once - one greedy line can hand a rival the board." }
    verdict = if playing(m) { "Selected flips ${flips_at(m).to_str()}." }
        else { "Final: ${status(m)}. A discs ${score(m, 1).to_str()}, assists ${assists(m).to_str()}, adjusted ${adjusted(m).to_str()}, grade ${grade(m)}. Next: rotated board, CPU steps up." }
    notice = if m.notice == "" { "" } else { "\nNotice: ${m.notice}" }
    "COMPASS FLIP   ${status(m)}\n${setup}${grid}\n${scores}\n${goal}\n${danger}\n${verdict}${notice}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), id_cohort_spec(m))

id_raw_records : Model -> Str
id_raw_records = |m| {
    next_cpu = if cpu(m) { "true" } else { "false" }
    points = List.fold(seats, "", |s, side| "${s}\"p${side.to_str()}\":${score(m, side).to_str()},")
    summary = "Compass Flip round ${m.round.to_str()} / ${status(m)} / ${List.len(m.turns).to_str()} moves / grade ${grade(m)}"
    result = "{\"app_id\":\"compass-flip\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${adjusted(m).to_str()},\"outcome\":\"${m.outcome}\",\"summary\":\"${summary}\"}"
    "{${points}\"score\":${adjusted(m).to_str()},\"discs\":${score(m, 1).to_str()},\"assists\":${assists(m).to_str()},\"grade\":\"${grade(m)}\",\"round\":${m.round.to_str()},\"turns\":${List.len(m.turns).to_str()},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${next_cpu},\"app_result\":${result}}"
}

# F1 is the legacy tape (seed/humans/difficulty/cursor/turns) and
# is emitted byte-identically for a round-1 match with no assists,
# so old snapshots and idle state are unchanged. F2 adds
# round/hints/undos/autos when any of them is non-default, so an
# assist tally cannot be laundered away by saving and restoring.
# Restore replays the turns and demands the canonical string, so
# forged boards, scores or tallies cannot be smuggled in.
snapshot : Model -> Str
snapshot = |m| {
    base = "${RocText.zero_pad(m.seed, 2)}${RocText.zero_pad(m.humans, 2)}${RocText.zero_pad(m.difficulty, 2)}${RocText.zero_pad(m.cursor, 2)}"
    header = if m.round == 1 and assists(m) == 0 { "F1${base}" }
        else { "F2${base}${RocText.zero_pad(m.round, 2)}${RocText.zero_pad(m.hints, 2)}${RocText.zero_pad(m.undos, 2)}${RocText.zero_pad(m.autos, 2)}" }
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
    tag = match Str.from_utf8(List.sublist(bytes, { start: 0, len: 2 })) { Ok(t) => t, Err(_) => "" }
    head = if tag == "F2" { 18 } else { 10 }
    if (tag != "F1" and tag != "F2") or size < head or size > head + 66 or size % 2 != 0 {
        init(0)
    } else {
        humans = number(bytes, 4)
        difficulty = number(bytes, 6)
        cursor = number(bytes, 8)
        round = if tag == "F2" { number(bytes, 10) } else { 1 }
        hints = if tag == "F2" { number(bytes, 12) } else { 0 }
        undos = if tag == "F2" { number(bytes, 14) } else { 0 }
        autos = if tag == "F2" { number(bytes, 16) } else { 0 }
        fresh = init(number(bytes, 2))
        start = { ..fresh, humans: humans, difficulty: difficulty, round: round, hints: hints, undos: undos, autos: autos }
        actions = List.map_with_index(List.repeat("", (size - head) / 2), |_slot, i| number(bytes, head + i * 2))
        replay = List.fold(actions, start, commit)
        candidate = { ..replay, cursor: cursor }
        invalid = if cpu(replay) or !playing(replay) { cursor != 0 } else { cursor >= List.len(replay.choices) }
        if humans < 1 or humans > 4 or difficulty < 1 or difficulty > 3 or round < 1 or round > 99 or invalid or snapshot(candidate) != text {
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
        after = { ..m, board: apply_move(m.board, 1, move) }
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
    and restore(snapshot(prev)) == prev and Str.contains(update(start, 1, "c").notice, "human")
    and update(start, 0, "x") == start and Str.contains(update(start, 1, "?").notice, "Unknown")
    and List.len(update(start, 1, "?").turns) == 0
    and Str.contains(update(a, 1, "x").notice, "CPU") and List.len(update(a, 1, "x").turns) == 1
    and Str.contains(update(a, 1, "u").notice, "locked") and Str.contains(update(a, 1, "v").notice, "locked")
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
    and Str.contains(update(last, 1, "x").notice, "Match over") and update(last, 1, "reset") == start
    and Str.contains(view(last), "Buttons: [Next]") and Str.contains(records(last), last.outcome)
}

# Lane SF: hint/undo/next/buttons/aliases.
expect {
    start = init(6)
    a = update(start, 1, "x")
    b = update(a, 1, "c")
    hinted = update(start, 1, "hint")
    last = List.fold(List.repeat("", 33), start, |m, _| update(m, 1, if cpu(m) { "c" } else { "b" }))
    undo_move(b).board == a.board and undo_move(b).turns == a.turns and undo_move(b).undos == 1
    and update(b, 1, "undo").board == a.board
    # Hint maximises the Hard rating (corner/edge value), not raw
    # flips: on the seed-6 rotated board it picks corner 48
    # (1 flip, rate 201) over cursor-0 edge 4 (2 flips, rate 82).
    # The old unrotated board hid this: cursor 0 was the corner.
    and rate(start.board, 1, at(start.choices, hinted.cursor), 3) >= rate(start.board, 1, at(start.choices, 0), 3)
    and at(start.choices, hinted.cursor) == 48 and flips_at(hinted) == 1
    and update(start, 1, "right").cursor == 1 and update(start, 1, "left").cursor + 1 == List.len(start.choices)
    and update(last, 1, "next").seed == 7 and List.len(update(last, 1, "next").turns) == 0
    and Str.contains(view(start), "[Play]") and Str.contains(view(last), "[Next]")
}

# Canonicalisation + state-aware buttons + feedback: bracketed,
# capitalised and aliased labels drive the identical command, no
# advertised button is dead, and every rejection explains itself.
expect {
    start = init(6)
    a = update(start, 1, "[PLAY]")
    Str.contains(view(start), "GOAL:") and Str.contains(view(start), "DANGER:")
    and Str.contains(view(start), "Buttons: [Left] [Right] [Play] [Hint] [Auto] [Humans] [Level] [Reset] [Help]")
    and a == update(start, 1, "x") and update(start, 1, " Right ").cursor == 1
    and update(start, 1, "[>]").cursor == 1 and update(start, 1, "AUTO").autos == 1
    and List.len(update(start, 1, "AUTO").turns) == 1 and update(a, 1, "Reset").turns == []
    and update(a, 1, "Reset").humans == start.humans
    and Str.contains(view(a), "Buttons: [Cpu] [Undo] [Reset] [Help]")
    and !Str.contains(view(a), "[Play]") and !Str.contains(view(a), "[Hint]")
    and Str.contains(update(start, 1, "next").notice, "after the match")
    and update(start, 1, "next").cursor == start.cursor
    and update(start, 1, "humans").humans == 2 and update(start, 1, "[Level]").difficulty == 3
    and Str.contains(update(start, 1, "help").notice, "Goal:")
    and Str.contains(update(start, 1, "undo").notice, "Nothing to undo")
}

# Assists cost and cannot be refunded: hint charges, undo charges
# more without clearing the hint, the F2 tape carries the tally,
# and the legacy F1 idle tape is byte-identical.
expect {
    start = init(6)
    hinted = update(start, 1, "hint")
    played = update(hinted, 1, "play")
    undone = update(played, 1, "undo")
    snapshot(start) == "F106010200" and restore("F106010200") == start
    and hinted.hints == 1 and Str.contains(snapshot(hinted), "F2")
    and restore(snapshot(hinted)).hints == 1
    and snapshot(restore(snapshot(hinted))) == snapshot(hinted)
    and undone.hints == 1 and undone.undos == 1 and assists(undone) == 2
    and adjusted({ ..start, hints: 99 }) == 0
    and restore("F2060102000100000000") == init(0)
}

# Win reachable: best-rated human moves against Easy CPUs take the
# board; grade is computed from discs minus assist cost.
expect {
    start = update(update(init(6), 1, "v"), 1, "v")
    last = List.fold(List.repeat("", 40), start, |m, _|
        if !playing(m) { m }
        else if cpu(m) { update(m, 1, "cpu") }
        else { update({ ..m, cursor: best_index(m) }, 1, "play") })
    start.difficulty == 1 and !playing(last) and last.outcome == "p1"
    and score(last, 1) == 17 and grade(last) == "A" and assists(last) == 0
    and Str.contains(view(last), "grade A") and Str.contains(records(last), "\"grade\":\"A\"")
    and update(last, 1, "next").round == 2 and update(last, 1, "next").difficulty == 2
    and update(last, 1, "next").seed == 7
}

# Lose reachable: worst-rated human moves against Hard CPUs are
# wiped out; the result cannot be undone, and Next escalates.
expect {
    start = update(init(6), 1, "v")
    last = List.fold(List.repeat("", 40), start, |m, _|
        if !playing(m) { m }
        else if cpu(m) { update(m, 1, "cpu") }
        else { update({ ..m, cursor: worst_index(m) }, 1, "play") })
    start.difficulty == 3 and !playing(last) and last.outcome == "p3"
    and score(last, 1) == 0 and grade(last) == "D"
    and Str.contains(update(last, 1, "undo").notice, "cannot erase")
    and update(last, 1, "undo").outcome == "p3"
    and Str.contains(view(last), "Buttons: [Next] [Reset] [Help]")
    and !Str.contains(view(last), "[Undo]")
    and update(last, 1, "next").round == 2 and update(last, 1, "next").difficulty == 3
    and update(last, 1, "reset").seed == 6 and update(last, 1, "reset").round == 1
    and restore(snapshot(last)) == last
}

# Dynamic Cohort: selecting difficulty updates emitted board_variant and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}
