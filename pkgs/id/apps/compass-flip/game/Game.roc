# Compass Flip
import lib.RocText


Model : {
    board : List(U64), choices : List(U64), turns : List(U64),
    cursor : U64, seat : U64, humans : U64, difficulty : U64,
    seed : U64, outcome : Str,
    # Lane XF: notice is a message code (0 = none) so rejected input
    # is never silent; the assist counters price hint/undo/auto/reset
    # into the grade; stage/wins carry escalation across matches.
    notice : U64, hints : U64, undos : U64, autos : U64,
    resets : U64, stage : U64, wins : U64,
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
    notice: 0, hints: 0, undos: 0, autos: 0,
    resets: 0, stage: 1, wins: 0,
}

# Counters snapshot as two digits, so they saturate instead of
# overflowing the tape.
cap99 : U64 -> U64
cap99 = |n| if n >= 99 { 99 } else { n + 1 }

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
        landed = { ..m, board: board, cursor: 0, turns: turns, choices: [], notice: 0 }
        done = finish_turn(landed, move)
        # A skipped seat means somebody had no legal move: say so
        # instead of silently jumping the turn order.
        if playing(done) and done.seat != m.seat % 4 + 1 { { ..done, notice: 9 } }
        else { done }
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
# snapshot tape stays canonical. It is charged to the grade and the
# assist counters survive it, so rewinding cannot launder a match.
# Hint points the cursor at the move the Hard rating likes best; it
# never plays it for you, there are only three per match, and one is
# spent only when it actually moves the cursor to new information.
undo_move : Model -> Model
undo_move = |m|
    if List.len(m.turns) == 0 { m }
    else {
        start = { ..init(m.seed), humans: m.humans, difficulty: m.difficulty }
        replayed = List.fold(List.take_first(m.turns, List.len(m.turns) - 1), start, commit)
        {
            ..replayed, hints: m.hints, undos: cap99(m.undos), autos: m.autos,
            resets: m.resets, stage: m.stage, wins: m.wins, notice: 5,
        }
    }

hint_move : Model -> Model
hint_move = |m|
    if m.hints >= 3 { { ..m, notice: 4 } }
    else {
        order = List.map_with_index(m.choices, |_move, i| i)
        best = List.fold(order, { index: 0, rating: 0 }, |acc, i| {
            value = rate(m.board, m.seat, at(m.choices, i), 3)
            if value > acc.rating { { index: i, rating: value } } else { acc }
        })
        if best.index == m.cursor { { ..m, notice: 3 } }
        else { { ..m, cursor: best.index, hints: cap99(m.hints), notice: 3 } }
    }

# Auto delegates a human turn to the CPU rating. It stays available
# (a stuck player can always finish) but each use is charged, so an
# auto-carried win cannot grade like an unaided one.
human_auto : Model -> Model
human_auto = |m| {
    played = auto_play(m)
    { ..played, autos: cap99(m.autos), notice: 6 }
}

# Reset restarts the same seed and stage but keeps every assist
# counter: resetting is a way out of a bad board, not a grade wash.
reset_match : Model -> Model
reset_match = |m| {
    ..init(m.seed), humans: m.humans, difficulty: m.difficulty,
    hints: m.hints, undos: m.undos, autos: m.autos,
    resets: cap99(m.resets), stage: m.stage, wins: m.wins, notice: 7,
}

# Next deals seed+1. Winning as A raises the stage (and with it the
# target margin); losing or drawing retries the same stage, so the
# escalation never death-spirals.
next_match : Model -> Model
next_match = |m| {
    won = m.outcome == "p1"
    {
        ..init(m.seed + 1), humans: m.humans, difficulty: m.difficulty,
        stage: if won { cap99(m.stage) } else { m.stage },
        wins: if won { cap99(m.wins) } else { m.wins }, notice: 7,
    }
}

flips_at : Model -> U64
flips_at = |m|
    if playing(m) { List.fold(directions, 0, |n, dir| n + run(m.board, m.seat, at(m.choices, m.cursor), dir, 0)) }
    else { 0 }

# Goal and grade. A is the protagonist seat: the stage sets the
# margin A must win by, and assists are subtracted from that margin
# before grading, so hint/undo/auto/reset farming caps the grade.
target_margin : Model -> U64
target_margin = |m| if m.stage > 10 { 12 } else { m.stage + 2 }

penalty : Model -> U64
penalty = |m| m.hints + m.undos * 2 + m.autos * 3 + m.resets * 4

best_rival : Model -> U64
best_rival = |m| List.fold([2, 3, 4], 0, |n, side| {
    count = score(m, side)
    if count > n { count } else { n }
})

grade : Model -> Str
grade = |m| {
    mine = score(m, 1)
    rival = best_rival(m)
    need = target_margin(m)
    eff = if mine > rival + penalty(m) { mine - rival - penalty(m) } else { 0 }
    if eff >= need + 6 { "S" }
    else if eff >= need + 3 { "A" }
    else if eff >= need { "B" }
    else if mine > rival and eff >= 1 { "C" }
    else if mine + 3 >= rival { "D" }
    else { "F" }
}

leader : Model -> { seat : U64, count : U64 }
leader = |m| List.fold(seats, { seat: 1, count: score(m, 1) }, |acc, side| {
    count = score(m, side)
    if count > acc.count { { seat: side, count: count } } else { acc }
})

# A rival with a legal corner move is the sharpest threat on the
# board: a corner disc can never be bracketed back.
corner_threat : Model -> Bool
corner_threat = |m| List.any([2, 3, 4], |side|
    List.any(legal(m.board, side), |move| move == 0 or move == 6 or move == 42 or move == 48))

danger_line : Model -> Str
danger_line = |m|
    if !playing(m) { "DANGER: none - match over, final grade ${grade(m)}" }
    else if corner_threat(m) { "DANGER: a rival can take a corner - corners never flip back" }
    else if best_rival(m) >= score(m, 1) + 5 {
        "DANGER: best rival leads A by ${(best_rival(m) - score(m, 1)).to_str()}"
    } else if score(m, 0) <= 4 and best_rival(m) >= score(m, 1) {
        "DANGER: ${score(m, 0).to_str()} cells left and A is not leading"
    } else {
        lead = leader(m)
        "DANGER: none yet - leader ${mark(lead.seat)} ${lead.count.to_str()}, ${score(m, 0).to_str()} cells left"
    }

goal_line : Model -> Str
goal_line = |m| {
    pace = if playing(m) { "grade pace" } else { "final grade" }
    "GOAL stage ${m.stage.to_str()}: A wins by ${target_margin(m).to_str()}+ (wins ${m.wins.to_str()}) | ${pace} ${grade(m)} | assists hint ${m.hints.to_str()}/3 undo ${m.undos.to_str()} auto ${m.autos.to_str()} reset ${m.resets.to_str()} (-${penalty(m).to_str()})"
}

notice_text : Model -> Str
notice_text = |m| {
    hints_left = if m.hints >= 3 { 0 } else { 3 - m.hints }
    if m.notice == 1 { "Unknown command - type help for the list. Nothing changed." }
    else if m.notice == 2 { "Not now: that command does not apply in this state. Nothing changed." }
    else if m.notice == 3 { "Hint: cursor on the Hard-rated move (hints left ${hints_left.to_str()})." }
    else if m.notice == 4 { "No hints left this match - play unaided or use auto (charged)." }
    else if m.notice == 5 { "Undone one turn (charged to the grade)." }
    else if m.notice == 6 { "Auto played that turn for you (charged to the grade)." }
    else if m.notice == 7 { "New match dealt. Stage ${m.stage.to_str()}, target margin ${target_margin(m).to_str()}." }
    else if m.notice == 8 { "Setup is locked once play starts - reset to change humans/level." }
    else if m.notice == 9 { "A seat had no legal move and passed." }
    else if m.notice == 10 { "Commands: left right play hint auto cpu undo humans level next reset help, or a cell like c3. Keys a/d/x/b/c/z/u/v." }
    else if m.notice == 11 { "Illegal cell: no bracket there. Only highlighted legal moves play." }
    else if m.notice == 12 { "Nothing to undo yet." }
    else { "" }
}

coord : U64 -> Str
coord = |move| {
    col = match List.get(["a", "b", "c", "d", "e", "f", "g"], move % 7) {
        Ok(s) => s
        Err(_) => "?"
    }
    "${col}${(move / 7 + 1).to_str()}"
}

# A two-character cell like c3, or 49 when the text is not a cell.
coord_cell : Str -> U64
coord_cell = |key| {
    bytes = Str.to_utf8(key)
    if List.len(bytes) != 2 { 49 }
    else {
        col = match List.get(bytes, 0) {
            Ok(b) => b
            Err(_) => 0
        }
        row = match List.get(bytes, 1) {
            Ok(b) => b
            Err(_) => 0
        }
        if col >= 97 and col <= 103 and row >= 49 and row <= 55 {
            (row - 49).to_u64() * 7 + (col - 97).to_u64()
        } else { 49 }
    }
}

choice_index : Model, U64 -> U64
choice_index = |m, cell| List.fold(
    List.map_with_index(m.choices, |_move, i| i), 99,
    |acc, i| if at(m.choices, i) == cell { i } else { acc })

# Every surface drives the same commands: the declared Buttons row,
# the text box and the Quake terminal all send a label verbatim, so
# canonicalise case, surrounding space and brackets before dispatch.
# "[Play]", "Play" and "play" are one command, never a dead button.
canonical : Str -> Str
canonical = |raw| {
    unbracketed = Str.join_with(Str.split_on(Str.join_with(Str.split_on(Str.trim(raw), "["), ""), "]"), "")
    RocText.lowercase(Str.trim(unbracketed))
}

# Declared verbatim: each bracketed label is a command update
# accepts in exactly this state, so no button is ever dead.
buttons_line : Model -> Str
buttons_line = |m| {
    undo_seg = if List.len(m.turns) > 0 { " [undo]" } else { "" }
    if !playing(m) { "Buttons: [next]${undo_seg} [reset] [help]" }
    else if cpu(m) { "Buttons: [cpu]${undo_seg} [reset] [help]" }
    else if List.len(m.turns) == 0 {
        "Buttons: [humans] [level] [left] [right] [play] [hint] [auto] [reset] [help]"
    } else { "Buttons: [left] [right] [play] [hint] [auto]${undo_seg} [reset] [help]" }
}

update : Model, U64, Str -> Model
update = |m, pid, raw|
    if pid == 0 { m }
    else {
        key = canonical(raw)
        # Only the host heartbeat is silent; every other rejected
        # command lands a notice instead of a silent no-op.
        if key == "" or key == "tick" { m }
        else if key == "help" or key == "?" { { ..m, notice: 10 } }
        else if key == "reset" or key == "restart" or key == "retry" { reset_match(m) }
        else if key == "next" or key == "n" or key == "again" {
            if playing(m) { { ..m, notice: 2 } } else { next_match(m) }
        } else if key == "undo" or key == "z" {
            if List.len(m.turns) == 0 { { ..m, notice: 12 } } else { undo_move(m) }
        } else if !playing(m) {
            # Enter is the universal advance: it deals the next match
            # here, plays the selection on a human turn and steps the
            # CPU on a computer turn.
            if key == "enter" { next_match(m) } else { { ..m, notice: 2 } }
        } else if key == "u" or key == "humans" {
            if List.len(m.turns) == 0 { { ..m, humans: m.humans % 4 + 1, notice: 0 } }
            else { { ..m, notice: 8 } }
        } else if key == "v" or key == "level" {
            if List.len(m.turns) == 0 { { ..m, difficulty: m.difficulty % 3 + 1, notice: 0 } }
            else { { ..m, notice: 8 } }
        } else if cpu(m) {
            # Hint/play/cursor work used to leak into CPU turns (and a
            # CPU-turn hint broke snapshot restore); now they answer.
            if key == "c" or key == "cpu" or key == "enter" { auto_play(m) }
            else { { ..m, notice: 2 } }
        } else if key == "hint" or key == "h" { hint_move(m) }
        else if key == "b" or key == "auto" { human_auto(m) }
        else if key == "x" or key == "play" or key == "enter" or key == "space" { commit(m, m.cursor) }
        else if key == "a" or key == "left" or key == "<" or key == "arrowleft" {
            { ..m, cursor: (m.cursor + List.len(m.choices) - 1) % List.len(m.choices), notice: 0 }
        } else if key == "d" or key == "right" or key == ">" or key == "arrowright" {
            { ..m, cursor: (m.cursor + 1) % List.len(m.choices), notice: 0 }
        } else if coord_cell(key) != 49 {
            cell = coord_cell(key)
            index = choice_index(m, cell)
            if index == 99 { { ..m, notice: 11 } } else { commit(m, index) }
        } else { { ..m, notice: 1 } }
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
    selected = if playing(m) and !cpu(m) {
        "selected ${coord(move)} flips ${flips_at(m).to_str()} of ${List.len(m.choices).to_str()} legal\n"
    } else if !playing(m) { "next deals another match (stage up if A won)\n" }
    else { "" }
    notice = if m.notice == 0 { "" } else { "${notice_text(m)}\n" }
    "COMPASS FLIP   ${status(m)}\n${setup}\n${goal_line(m)}\n${danger_line(m)}${grid}\n${scores}\nBracket rivals in any direction. Most discs wins.\n${notice}${selected}${buttons_line(m)}\nKeys a/d/x/b/c/z/u/v or type a cell like c3; ~ terminal, same commands."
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
    "{${points}\"score\":${score(m, 1).to_str()},\"turns\":${List.len(m.turns).to_str()},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${next_cpu},\"stage\":${m.stage.to_str()},\"wins\":${m.wins.to_str()},\"target\":${target_margin(m).to_str()},\"grade\":\"${grade(m)}\",\"penalty\":${penalty(m).to_str()},\"hints\":${m.hints.to_str()},\"undos\":${m.undos.to_str()},\"autos\":${m.autos.to_str()},\"resets\":${m.resets.to_str()},\"app_result\":${result}}"
}

# F2 adds the notice code, assist counters and stage/wins to the
# header. Legacy F1 snapshots still restore (counters default to a
# fresh match) and are canonicalised against the F1 spelling.
snapshot : Model -> Str
snapshot = |m| {
    header = "F2${RocText.zero_pad(m.seed, 2)}${RocText.zero_pad(m.humans, 2)}${RocText.zero_pad(m.difficulty, 2)}${RocText.zero_pad(m.cursor, 2)}${RocText.zero_pad(m.notice, 2)}${RocText.zero_pad(m.hints, 2)}${RocText.zero_pad(m.undos, 2)}${RocText.zero_pad(m.autos, 2)}${RocText.zero_pad(m.resets, 2)}${RocText.zero_pad(m.stage, 2)}${RocText.zero_pad(m.wins, 2)}"
    List.fold(m.turns, header, |s, n| "${s}${RocText.zero_pad(n, 2)}")
}

legacy_snapshot : Model -> Str
legacy_snapshot = |m| {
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

# Replay the move tape from the header settings, then check the
# whole string is the canonical spelling of the replayed state.
restore_tape : Str, U64, U64, Model -> Model
restore_tape = |text, header, legacy, head| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    start = { ..init(head.seed), humans: head.humans, difficulty: head.difficulty }
    actions = List.map_with_index(List.repeat("", (size - header) / 2), |_slot, i| number(bytes, header + i * 2))
    replay = List.fold(actions, start, commit)
    candidate = {
        ..replay, cursor: head.cursor, notice: head.notice, hints: head.hints,
        undos: head.undos, autos: head.autos, resets: head.resets,
        stage: head.stage, wins: head.wins,
    }
    invalid = if cpu(replay) or !playing(replay) { head.cursor != 0 }
        else { head.cursor >= List.len(replay.choices) }
    expected = if legacy == 1 { legacy_snapshot(candidate) } else { snapshot(candidate) }
    if head.humans < 1 or head.humans > 4 or head.difficulty < 1 or head.difficulty > 3
        or head.notice > 12 or head.stage < 1 or invalid or expected != text {
        init(0)
    } else {
        candidate
    }
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    if Str.starts_with(text, "F2") and size >= 24 and size <= 90 and size % 2 == 0 {
        head = {
            ..init(number(bytes, 2)), humans: number(bytes, 4),
            difficulty: number(bytes, 6), cursor: number(bytes, 8),
            notice: number(bytes, 10), hints: number(bytes, 12),
            undos: number(bytes, 14), autos: number(bytes, 16),
            resets: number(bytes, 18), stage: number(bytes, 20),
            wins: number(bytes, 22),
        }
        restore_tape(text, 24, 0, head)
    } else if Str.starts_with(text, "F1") and size >= 10 and size <= 76 and size % 2 == 0 {
        head = {
            ..init(number(bytes, 2)), humans: number(bytes, 4),
            difficulty: number(bytes, 6), cursor: number(bytes, 8),
        }
        restore_tape(text, 10, 1, head)
    } else {
        init(0)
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
    and restore(snapshot(prev)) == prev and update(start, 1, "c").notice == 2
    and update(start, 0, "x") == start and update(start, 1, "bogus").notice == 1
    and update(start, 1, "?").notice == 10 and update(start, 1, "tick") == start
    and update(a, 1, "x").notice == 2 and update(a, 1, "u").notice == 8
    and update(a, 1, "v").notice == 8 and update(a, 1, "hint").notice == 2
    and update(a, 1, "hint").cursor == 0 and restore(snapshot(update(a, 1, "hint"))) == update(a, 1, "hint")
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
    and update(last, 1, "x").notice == 2 and update(last, 1, "reset").board == start.board
    and List.len(update(last, 1, "reset").turns) == 0 and update(last, 1, "reset").resets == 1
    and update(last, 1, "reset").autos == last.autos and last.autos > 0
    and Str.contains(view(last), "another match") and Str.contains(records(last), last.outcome)
}

# Lane SF: hint/undo/next/buttons/aliases.
expect {
    start = init(6)
    a = update(start, 1, "x")
    b = update(a, 1, "c")
    hinted = update(start, 1, "hint")
    last = List.fold(List.repeat("", 33), start, |m, _| update(m, 1, if cpu(m) { "c" } else { "b" }))
    undo_move(b).board == a.board and undo_move(b).turns == a.turns and undo_move(b).undos == 1
    and update(b, 1, "undo").board == a.board and flips_at(hinted) >= flips_at(start)
    and update(start, 1, "right").cursor == 1 and update(start, 1, "left").cursor + 1 == List.len(start.choices)
    and update(last, 1, "next").seed == 7 and List.len(update(last, 1, "next").turns) == 0
    and Str.contains(view(start), "Buttons: [humans] [level] [left] [right] [play]")
    and Str.contains(view(last), "Buttons: [next]")
}

# Lane XF: declared button labels, capitalised and bracketed forms
# all drive the same command; invalid input answers with a notice;
# cells play directly; goal/danger/grade are always on screen.
expect {
    start = init(6)
    update(start, 1, "[Play]") == update(start, 1, "play")
    and update(start, 1, "PLAY") == update(start, 1, "play")
    and update(start, 1, " [Hint] ") == update(start, 1, "hint")
    and update(start, 1, "[left]").cursor == update(start, 1, "left").cursor
    and update(start, 1, "next").notice == 2 and update(start, 1, "undo").notice == 12
    and List.len(update(start, 1, "a1").turns) == 1
    and update(start, 1, "[A1]") == update(start, 1, "a1")
    and update(start, 1, "b1").notice == 11 and List.len(update(start, 1, "b1").turns) == 0
    and Str.contains(view(start), "GOAL stage 1") and Str.contains(view(start), "DANGER:")
    and Str.contains(view(start), "grade pace") and Str.contains(records(start), "\"grade\"")
}

# Lane XF: assists are finite and charged, and reset cannot wash
# them away. Three hints per match, spent only on new information.
expect {
    start = init(6)
    h1 = update(update(start, 1, "left"), 1, "hint")
    h2 = update(update(h1, 1, "left"), 1, "hint")
    h3 = update(update(h2, 1, "left"), 1, "hint")
    h4 = update(update(h3, 1, "left"), 1, "hint")
    played = update(update(h3, 1, "play"), 1, "cpu")
    reset = update(played, 1, "reset")
    h1.hints == 1 and h3.hints == 3 and h4.hints == 3 and h4.notice == 4
    and update(h1, 1, "hint").hints == 1 and penalty(h3) == 3
    and reset.hints == 3 and reset.resets == 1 and List.len(reset.turns) == 0
    and restore(snapshot(h4)) == h4 and restore(snapshot(reset)) == reset
}

# Lane XF: legacy F1 snapshots still restore to the same state,
# and a tampered F2 header is rejected to a fresh game.
expect {
    start = init(6)
    restore("F106010200") == start
    and restore("F10601020000") == update(start, 1, "play")
    and Str.starts_with(snapshot(start), "F2")
    and restore(snapshot(start)) == start
    and restore("F20601020099000000000100") == init(0)
}

# Lane XF: a full win played to completion. Easy CPU, A always
# plays the first legal move unaided: 32 discs, S grade, and next
# escalates to stage 2 with the win banked.
expect {
    easy = update(update(init(6), 1, "level"), 1, "level")
    won = List.fold(List.repeat("", 99), easy, |m, _|
        if !playing(m) { m } else if cpu(m) { update(m, 1, "cpu") } else { update(m, 1, "play") })
    nxt = update(won, 1, "[Next]")
    easy.difficulty == 1 and won.outcome == "p1" and score(won, 1) == 32
    and grade(won) == "S" and penalty(won) == 0 and restore(snapshot(won)) == won
    and Str.contains(view(won), "final grade S") and Str.contains(view(won), "Buttons: [next]")
    and nxt.seed == 7 and nxt.stage == 2 and nxt.wins == 1 and List.len(nxt.turns) == 0
    and target_margin(nxt) == 4 and update(won, 1, "enter") == nxt
}

# Lane XF: a full loss played to completion. Hard CPU, A always
# plays the last legal move: C takes it, F grade, and next retries
# the same stage instead of escalating or dead-ending.
expect {
    hard = update(init(0), 1, "level")
    lost = List.fold(List.repeat("", 99), hard, |m, _|
        if !playing(m) { m }
        else if cpu(m) { update(m, 1, "cpu") }
        else if m.cursor == 0 and List.len(m.choices) > 1 { update(m, 1, "left") }
        else { update(m, 1, "play") })
    nxt = update(lost, 1, "next")
    hard.difficulty == 3 and lost.outcome == "p3" and score(lost, 1) == 9
    and grade(lost) == "F" and restore(snapshot(lost)) == lost
    and Str.contains(view(lost), "final grade F")
    and nxt.seed == 1 and nxt.stage == 1 and nxt.wins == 0 and List.len(nxt.turns) == 0
    and playing(nxt) and Str.contains(view(nxt), "GOAL stage 1")
}
