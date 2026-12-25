# Knight's Tour: move a knight in L-steps to unvisited squares.
# Goal: visit every square exactly once. A move is two digits "rc"
# (row, column). Buttons (case/space/bracket-insensitive, same words
# typed in the text box): Go plays the Warnsdorff hint, Hint toggles
# that hint, Undo takes back a move, Next banks a won board and
# levels up (5x5 -> 6x6 -> 8x8 -> 8x8...) or retries after a dead
# end / give-up with nothing banked, Reset restarts this board, and
# Size5/Size6/Size8 start a fresh run. Hint/Go/Undo each cost a
# 5-point assist, so autoplaying a tour scores less than riding it.
Model : {
    seed : U64,
    size : U64,
    visited : List(U64),
    hint_on : Bool,
    level : U64,
    banked : U64,
    assists : U64,
    notice : Str,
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

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: view,
    }
}

## Result.with_default does not exist in the pinned Roc nightly;
## this is the local equivalent.
with_default : Try(a, e), a -> a
with_default = |result, fallback| match result {
    Ok(value) => value
    Err(_) => fallback
}

goal_notice : Str
goal_notice = "Visit every square exactly once."

base_model : U64, U64, U64, U64, Str -> Model
base_model = |seed, size, level, banked, notice|
    { seed, size, visited: [seed % (size * size)], hint_on: Bool.False, level, banked, assists: 0, notice }

init : U64 -> Model
init = |seed| base_model(seed, 8, 1, 0, goal_notice)

fresh : U64, U64 -> Model
fresh = |seed, size| base_model(seed, size, 1, 0, goal_notice)

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

## The list [0, 1, ..., n-1], built recursively.
range_list : U64 -> List(U64)
range_list = |n| if n == 0 { [] } else { List.append(range_list(n - 1), n - 1) }

row_of : Model, U64 -> U64
row_of = |m, pos| pos / m.size

col_of : Model, U64 -> U64
col_of = |m, pos| pos % m.size

diff : U64, U64 -> U64
diff = |a, b| if a >= b { a - b } else { b - a }

is_knight_move : Model, U64, U64 -> Bool
is_knight_move = |m, from, to| {
    dr = diff(row_of(m, from), row_of(m, to))
    dc = diff(col_of(m, from), col_of(m, to))
    (dr == 1 and dc == 2) or (dr == 2 and dc == 1)
}

current : Model -> U64
current = |m| List.last(m.visited) |> with_default(0)

legal_moves : Model -> List(U64)
legal_moves = |m|
    List.keep_if(range_list(m.size * m.size), |pos|
        !List.contains(m.visited, pos) and is_knight_move(m, current(m), pos))

won : Model -> Bool
won = |m| List.len(m.visited) == m.size * m.size

stuck : Model -> Bool
stuck = |m| !won(m) and List.is_empty(legal_moves(m))

## Warnsdorff: the legal move with the fewest onward moves.
hint : Model -> U64
hint = |m|
    List.fold(legal_moves(m), 999, |best, pos|
        if best == 999 or degree_of(m, pos) < degree_of(m, best) or (degree_of(m, pos) == degree_of(m, best) and pos < best) { pos } else { best })

degree_of : Model, U64 -> U64
degree_of = |m, pos|
    List.len(List.keep_if(range_list(m.size * m.size), |next|
        !List.contains(m.visited, next) and next != pos and is_knight_move(m, pos, next)))

## Legal moves that strand the knight at once (a tour-completing
## move has degree 0 too, but that is the win, not a trap).
trap_moves : Model -> U64
trap_moves = |m|
    if List.len(m.visited) + 1 == m.size * m.size {
        0
    } else {
        List.len(List.keep_if(legal_moves(m), |pos| degree_of(m, pos) == 0))
    }

rc_str : U64, U64 -> Str
rc_str = |pos, size| "${(pos / size).to_str()}${(pos % size).to_str()}"

## Board points before banking: per-square points grow with the
## level, a completed tour pays a level-scaled bonus plus a clean
## (no-assist) bonus, and every assist costs 5.
board_score : Model -> U64
board_score = |m| {
    per_square = 10 + (if m.level > 1 { (m.level - 1) * 5 } else { 0 })
    gross = List.len(m.visited) * per_square +
        (if won(m) { 250 * m.level } else { 0 }) +
        (if won(m) and m.assists == 0 { 100 } else { 0 })
    penalty = m.assists * 5
    if gross > penalty { gross - penalty } else { 0 }
}

total_score : Model -> U64
total_score = |m| m.banked + board_score(m)

digit : U8 -> U64
digit = |b| if b >= 48 and b <= 57 { (b - 48).to_u64() } else { 99 }

move_of : Model, Str -> U64
move_of = |m, text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) != 2 {
        999
    } else {
        r = digit(List.get(bytes, 0) |> with_default(0))
        c = digit(List.get(bytes, 1) |> with_default(0))
        if r >= m.size or c >= m.size { 999 } else { r * m.size + c }
    }
}

## Button labels, typed words and terminal input all land here:
## lower-case, and drop spaces, tabs, commas and brackets, so
## "Hint", "[Hint]", " HINT " and "size 5" all work.
normalize : Str -> Str
normalize = |raw|
    Str.from_utf8_lossy(List.map(
        List.keep_if(Str.to_utf8(raw), |b| !(b == 32 or b == 9 or b == 44 or b == 91 or b == 93)),
        |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

bump_assists : Model -> U64
bump_assists = |m| if m.assists >= 100000 { m.assists } else { m.assists + 1 }

next_seed : Model -> U64
next_seed = |m| if m.seed > 1000000000000 { m.seed % 1000000 + 1 } else { m.seed + 1 }

next_size : U64 -> U64
next_size = |size| if size == 5 { 6 } else { 8 }

## Append the end-of-board verdict to a move notice.
outcome_notice : Model, Str -> Str
outcome_notice = |m, base|
    if won(m) {
        "${base} Tour complete - Next banks ${board_score(m).to_str()} pts and levels up."
    } else if stuck(m) {
        "${base} Dead end - Undo to retry this board, or Next for a new start with no points banked."
    } else {
        base
    }

invalid_notice : Model, Str -> Str
invalid_notice = |m, cmd| {
    bytes = Str.to_utf8(cmd)
    if List.len(bytes) != 2 {
        "Unknown command - type Help for the controls."
    } else {
        r = digit(List.get(bytes, 0) |> with_default(0))
        c = digit(List.get(bytes, 1) |> with_default(0))
        if r > 9 or c > 9 {
            "Unknown command - type Help for the controls."
        } else if r >= m.size or c >= m.size {
            "Off the board - rows and columns run 0 to ${(m.size - 1).to_str()}."
        } else if List.contains(m.visited, r * m.size + c) {
            "Square ${cmd} is already visited."
        } else {
            "Not a knight move from ${rc_str(current(m), m.size)} to ${cmd} - pick a starred square."
        }
    }
}

attempt_move : Model, Str -> Model
attempt_move = |m, cmd| {
    pos = move_of(m, cmd)
    if won(m) {
        { ..m, notice: "Tour already complete - Next banks the points and levels up, or Reset rides it again." }
    } else if stuck(m) {
        { ..m, notice: "Dead end - Undo to retry this board, Next for a new start, or Reset." }
    } else if List.contains(legal_moves(m), pos) {
        moved = step_pos(m, pos)
        to_go = m.size * m.size - List.len(moved.visited)
        { ..moved, notice: outcome_notice(moved, "Moved to ${cmd} - ${to_go.to_str()} squares to go.") }
    } else {
        { ..m, notice: invalid_notice(m, cmd) }
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    cmd = normalize(raw)
    if cmd == "reset" or cmd == "restart" or cmd == "r" {
        base_model(m.seed, m.size, m.level, m.banked, goal_notice)
    } else if cmd == "next" or cmd == "new" or cmd == "n" {
        if won(m) {
            new_level = if m.level >= 99 { 99 } else { m.level + 1 }
            new_size = next_size(m.size)
            base_model(next_seed(m), new_size, new_level, m.banked + board_score(m),
                "Level ${new_level.to_str()} on a ${new_size.to_str()}x${new_size.to_str()} board - ${board_score(m).to_str()} pts banked.")
        } else if stuck(m) {
            base_model(next_seed(m), m.size, m.level, m.banked,
                "Dead end scored nothing - new start at level ${m.level.to_str()}.")
        } else {
            base_model(next_seed(m), m.size, m.level, m.banked,
                "Gave up that board - new start at level ${m.level.to_str()}, no points banked.")
        }
    } else if cmd == "go" or cmd == "auto" or cmd == "g" {
        if won(m) {
            { ..m, notice: "Tour already complete - Next banks the points and levels up." }
        } else if stuck(m) {
            { ..m, notice: "No move to play - Undo, Next or Reset." }
        } else {
            target = hint(m)
            moved = step_pos({ ..m, assists: bump_assists(m) }, target)
            { ..moved, notice: outcome_notice(moved, "Go played the hinted move ${rc_str(target, m.size)} (-5 pts assist).") }
        }
    } else if cmd == "hint" or cmd == "h" {
        if m.hint_on {
            { ..m, hint_on: Bool.False, notice: "Hint off." }
        } else if won(m) or stuck(m) {
            { ..m, notice: "No hint to give - the board is finished. Next or Reset." }
        } else {
            { ..m, hint_on: Bool.True, assists: bump_assists(m), notice: "Hint on (-5 pts assist) - follow the Hint line, or Go to play it." }
        }
    } else if cmd == "undo" or cmd == "back" or cmd == "u" {
        if List.len(m.visited) > 1 {
            { ..m, visited: List.drop_last(m.visited, 1), assists: bump_assists(m), notice: "Undid the last move (-5 pts assist)." }
        } else {
            { ..m, notice: "Nothing to undo - the knight is on its start square." }
        }
    } else if cmd == "help" or cmd == "?" {
        { ..m, notice: "Move with two digits rc (row then column), or Go, Hint, Undo, Next, Reset, Size5, Size6, Size8. Visit every square once - a dead end banks nothing." }
    } else if cmd == "size5" or cmd == "5x5" or cmd == "small" {
        base_model(m.seed, 5, 1, 0, "New run on a 5x5 board - level and banked score reset.")
    } else if cmd == "size6" or cmd == "6x6" or cmd == "medium" {
        base_model(m.seed, 6, 1, 0, "New run on a 6x6 board - level and banked score reset.")
    } else if cmd == "size8" or cmd == "8x8" or cmd == "large" {
        base_model(m.seed, 8, 1, 0, "New run on an 8x8 board - level and banked score reset.")
    } else {
        attempt_move(m, cmd)
    }
}

## Move to a board position when it is a legal knight move.
## (Notice/assist bookkeeping lives in update; restore replays
## through here without either.)
step_pos : Model, U64 -> Model
step_pos = |m, pos|
    if won(m) {
        m
    } else if List.contains(legal_moves(m), pos) {
        { ..m, visited: List.append(m.visited, pos) }
    } else {
        m
    }

## A two-digit decimal position from a snapshot chunk.
chunk_pos : Str -> U64
chunk_pos = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) != 2 {
        999
    } else {
        hi = digit(List.get(bytes, 0) |> with_default(0))
        lo = digit(List.get(bytes, 1) |> with_default(0))
        if hi > 9 or lo > 9 { 999 } else { hi * 10 + lo }
    }
}

pad : U64 -> Str
pad = |n| if n < 10 { " ${n.to_str()}" } else { n.to_str() }

board : Model -> Str
board = |m|
    List.fold(range_list(m.size * m.size), "", |s, pos| {
        step = List.fold_with_index(m.visited, 0, |found, visited_pos, i| if visited_pos == pos { i + 1 } else { found })
        legal = legal_moves(m)
        cell =
            if pos == current(m) { " K" }
            else if step != 0 { pad(step) }
            else if List.contains(legal, pos) { " *" }
            else { " ." }
        if col_of(m, pos) == m.size - 1 { "${s}${cell}\n" } else { "${s}${cell}" }
    })

view : Model -> Str
view = |m| {
    total = m.size * m.size
    moves = legal_moves(m)
    status =
        if won(m) { "Tour complete! Score ${total_score(m).to_str()} pts." }
        else if stuck(m) { "Dead end at ${List.len(m.visited).to_str()}/${total.to_str()} - board score lost. Score ${total_score(m).to_str()} pts." }
        else { "Visited ${List.len(m.visited).to_str()}/${total.to_str()}  Score ${total_score(m).to_str()} pts (banked ${m.banked.to_str()}, assists ${m.assists.to_str()})  ${List.len(moves).to_str()} moves" }
    danger =
        if won(m) or stuck(m) { "" }
        else if trap_moves(m) > 0 { "\nDANGER: ${trap_moves(m).to_str()} of ${List.len(moves).to_str()} moves strand the knight at once." }
        else if List.len(moves) == 1 { "\nDANGER: only one legal move remains." }
        else { "" }
    hint_line = if m.hint_on and !won(m) and !stuck(m) { "\nHint: ${rc_str(hint(m), m.size)} (fewest onward moves)" } else { "" }
    move_buttons = Str.join_with(List.map(moves, |pos| "[${rc_str(pos, m.size)}]"), " ")
    "KNIGHT'S TOUR ${m.size.to_str()}x${m.size.to_str()}  Level ${m.level.to_str()}\nGoal: visit all ${total.to_str()} squares exactly once - a dead end banks nothing.\n${board(m)}${status}\nNotice: ${m.notice}${danger}${hint_line}\nMoves: ${move_buttons}\nButtons: [Go] [Hint] [Undo] [Next] [Reset] [Size5] [Size6] [Size8]\nType two digits rc, or a button word (Help lists them)."
}

records : Model -> Str
records = |m| {
    outcome = if won(m) { "tour_complete" } else if stuck(m) { "dead_end" } else { "in_progress" }
    summary = "Knight's Tour level ${m.level.to_str()}: ${List.len(m.visited).to_str()} of ${(m.size * m.size).to_str()} squares on a ${m.size.to_str()}x${m.size.to_str()} board"
    result = "{\"app_id\":\"knight-tour\",\"result_kind\":\"completion\",\"players\":[\"rider\"],\"outcome\":\"${outcome}\",\"score\":${total_score(m).to_str()},\"summary\":\"${summary}\"}"
    "{\"visited\":${List.len(m.visited).to_str()},\"size\":${m.size.to_str()},\"level\":${m.level.to_str()},\"banked\":${m.banked.to_str()},\"assists\":${m.assists.to_str()},\"score\":${total_score(m).to_str()},\"app_result\":${result}}"
}

enc : U64 -> Str
enc = |n| "${(n / 10).to_str()}${(n % 10).to_str()}"

enc_moves : Model -> Str
enc_moves = |m| List.fold(List.drop_first(m.visited, 1), "", |s, pos| "${s}${enc(pos)}")

## K3 adds level/banked/assists/notice to the K2 layout. Notices
## never contain a colon, so the split stays exact.
snapshot : Model -> Str
snapshot = |m|
    "K3${m.size.to_str()}:${m.seed.to_str()}:${if m.hint_on { "h" } else { "" }}${enc_moves(m)}:${m.level.to_str()}:${m.banked.to_str()}:${m.assists.to_str()}:${m.notice}"

play : Model, List(Str) -> Model
play = |start, moves| List.fold(moves, start, |m, move| update(m, 1, move))

## Split a string of digit pairs into two-character moves.
chunks : Str -> List(Str)
chunks = |text| {
    bytes = Str.to_utf8(text)
    List.fold(range_list(List.len(bytes) / 2), [], |acc, i| {
        pair = List.sublist(bytes, { start: 2 * i, len: 2 })
        List.append(acc, Str.from_utf8_lossy(pair))
    })
}

num_or : Str, U64 -> U64
num_or = |text, fallback| U64.from_str(text) |> with_default(fallback)

restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, ":")
    head = List.get(parts, 0) |> with_default("")
    is_k3 = Str.starts_with(head, "K3")
    legacy = Str.starts_with(head, "K1") or Str.starts_with(head, "K2")
    if !((List.len(parts) == 3 and legacy) or (List.len(parts) == 7 and is_k3)) {
        init(0)
    } else {
        size = num_or(Str.from_utf8_lossy(List.drop_first(Str.to_utf8(head), 2)), 0)
        seed_text = List.get(parts, 1) |> with_default("")
        moves_text = List.get(parts, 2) |> with_default("")
        # Any seed is fine: a browser starts the game with the clock.
        match U64.from_str(seed_text) {
            Ok(seed) if size == 5 or size == 6 or size == 8 => {
                hint_on = Str.starts_with(moves_text, "h")
                plain = if hint_on { Str.from_utf8_lossy(List.drop_first(Str.to_utf8(moves_text), 1)) } else { moves_text }
                rebuilt0 = List.fold(List.map(chunks(plain), chunk_pos), fresh(seed, size), |acc, pos| step_pos(acc, pos))
                rebuilt =
                    if is_k3 {
                        { ..rebuilt0, hint_on: hint_on, level: num_or(List.get(parts, 3) |> with_default(""), 0), banked: num_or(List.get(parts, 4) |> with_default(""), 100000001), assists: num_or(List.get(parts, 5) |> with_default(""), 100001), notice: List.get(parts, 6) |> with_default("") }
                    } else {
                        { ..rebuilt0, hint_on: hint_on, notice: "Restored tour." }
                    }
                head_ok = head == "K1${size.to_str()}" or head == "K2${size.to_str()}" or head == "K3${size.to_str()}"
                moves_ok = moves_text == "${if hint_on { "h" } else { "" }}${enc_moves(rebuilt)}" and
                    !(Str.starts_with(head, "K1") and hint_on)
                numbers_ok =
                    if is_k3 {
                        rebuilt.level >= 1 and rebuilt.level <= 99 and
                        rebuilt.banked <= 100000000 and
                        rebuilt.assists <= 100000 and
                        rebuilt.level.to_str() == (List.get(parts, 3) |> with_default("")) and
                        rebuilt.banked.to_str() == (List.get(parts, 4) |> with_default("")) and
                        rebuilt.assists.to_str() == (List.get(parts, 5) |> with_default("")) and
                        rebuilt.notice != ""
                    } else {
                        Bool.True
                    }
                if head_ok and seed.to_str() == seed_text and moves_ok and numbers_ok { rebuilt } else { init(0) }
            }
            _ => init(0)
        }
    }
}

expect init(0).visited == [0] and init(65).visited == [1]
expect hint(init(0)) == 10
expect {
    tour = play(init(0), ["12", "24", "05", "17", "36", "57", "65"])
    tour.visited == [0, 10, 20, 5, 15, 30, 47, 53] and restore(snapshot(tour)) == tour
}
expect {
    # Seed 1766560007919 starts on square 47, the end of row 5.
    tour = play(init(1766560007919), ["hint"])
    tour.visited == [47] and restore(snapshot(tour)).seed == 1766560007919
}
# Invalid input used to be silent; now the board is unchanged but
# the notice says why (this expect encoded the silent bug).
expect {
    bad = play(init(0), ["11", "00", "99", "1"])
    bad.visited == [0] and Str.contains(bad.notice, "Unknown command") and
    Str.contains(play(init(0), ["11"]).notice, "Not a knight move") and
    Str.contains(play(init(0), ["00"]).notice, "already visited") and
    Str.contains(play(init(0), ["99"]).notice, "Off the board") and
    Str.contains(play(init(0), ["banana"]).notice, "Unknown command")
}
expect play(init(0), ["12", "00"]).visited == [0, 10]
expect play(init(0), ["12", "undo"]).visited == [0]
expect update(init(0), 1, "reset") == init(0)
expect {
    small = update(init(0), 1, "size 5")
    small.size == 5 and small.visited == [0] and Str.starts_with(snapshot(small), "K35:0:")
}
expect {
    toggled = update(init(0), 1, "hint")
    toggled.hint_on and !(update(toggled, 1, "hint")).hint_on
}
expect Str.contains(view(play(init(0), ["12"])), "Visited 2/64")
expect Str.contains(records(play(init(0), ["12"])), "\"visited\":2")
# Legacy K1/K2 saves restore the board (level 1, no banked points);
# their notice is the restore line, so compare the board, not the
# whole model, against a freshly played tour.
expect {
    legacy = restore("K18:0:10")
    legacy.visited == play(init(0), ["12"]).visited and legacy.level == 1 and legacy.banked == 0 and
    restore("K28:0:h10").hint_on and restore("K19:0:") == init(0) and restore("junk") == init(0)
}
expect restore(snapshot(update(init(0), 1, "hint"))) == update(init(0), 1, "hint")
expect update(init(0), 1, "go").visited == [0, 10]
expect Str.contains(view(init(0)), "[12]") and Str.contains(view(init(0)), " K")
# Declared buttons work as sent: capitalised, bracketed, spaced.
expect Str.contains(view(init(0)), "Buttons: [Go] [Hint] [Undo] [Next] [Reset] [Size5] [Size6] [Size8]")
expect {
    hinted = play(init(0), ["Hint"])
    hinted.hint_on and hinted.assists == 1 and
    play(init(0), [" [GO] "]).visited == [0, 10] and
    play(init(0), ["12", "Undo"]).visited == [0] and
    play(init(0), ["12", "Reset"]).visited == [0] and
    play(init(0), ["Size5"]).size == 5 and
    play(init(0), ["size 6"]).size == 6 and
    play(init(0), ["8x8"]).size == 8 and
    Str.contains(play(init(0), ["Help"]).notice, "two digits rc")
}
# Go is an assist: the square pays 10, the assist costs 5.
expect {
    auto = play(init(0), ["Go"])
    auto.assists == 1 and total_score(auto) == 15 and
    Str.contains(records(auto), "\"score\":15")
}
# A full 5x5 tour wins clean, banks 250 + 250 win + 100 clean,
# and Next levels up to the 6x6 board.
expect {
    tour = play(init(0), ["Size5", "12", "04", "23", "44", "32", "40", "21", "02", "10", "31", "43", "24", "03", "11", "30", "42", "34", "13", "01", "20", "41", "22", "14", "33"])
    won(tour) and board_score(tour) == 600 and
    Str.contains(view(tour), "Tour complete") and
    Str.contains(records(tour), "\"outcome\":\"tour_complete\"") and
    restore(snapshot(tour)) == tour
}
expect {
    tour = play(init(0), ["Size5", "12", "04", "23", "44", "32", "40", "21", "02", "10", "31", "43", "24", "03", "11", "30", "42", "34", "13", "01", "20", "41", "22", "14", "33", "Next"])
    tour.level == 2 and tour.size == 6 and tour.banked == 600 and List.len(tour.visited) == 1 and
    restore(snapshot(tour)) == tour
}
# The short 5x5 line strands the knight: lose, warn before the
# fatal move, and Next retries the level with nothing banked.
expect {
    danger = play(init(0), ["Size5", "12", "31", "23"])
    Str.contains(view(danger), "DANGER")
}
expect {
    dead = play(init(0), ["Size5", "12", "31", "23", "04"])
    stuck(dead) and Str.contains(view(dead), "Dead end") and
    Str.contains(records(dead), "\"outcome\":\"dead_end\"") and
    Str.contains(play(dead, ["12"]).notice, "Dead end")
}
expect {
    retry = play(init(0), ["Size5", "12", "31", "23", "04", "Next"])
    retry.level == 1 and retry.size == 5 and retry.banked == 0 and retry.visited == [1]
}
# Next mid-board is a give-up, not a dead button.
expect {
    gave_up = play(init(0), ["12", "Next"])
    gave_up.seed == 1 and List.len(gave_up.visited) == 1 and Str.contains(gave_up.notice, "Gave up")
}
