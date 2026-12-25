import lib.RocJson
import lib.RocText

# A game of Go on a 9x9 board, scored by area with a komi of 7. Two
# players share the board by default; send "solo" (or "cpu") and the CPU
# plays O, so one player gets a real arcade game: it captures, defends
# groups in atari, presses weak groups and passes when ahead. "hint"
# names the strongest point for the side to move, the view always shows
# the live area score and capture tally, and "next" deals a fresh board
# after a finished game, keeping the solo setting.
#
# State is an 81-character board string (nine rows of nine, top row
# first), the board before the last move (for the ko rule), whose turn it
# is, how many passes in a row have just been played, the move count and
# the winner. X (black) moves first. Players send a point as two digits,
# row then column ("44" is the centre), click it on the rendered board,
# send "pass", or send "reset". A stone that leaves an opponent group
# without liberties captures it; a move that leaves its own group without
# liberties, or that recreates the board from before the opponent's last
# move (ko), is ignored. Two passes in a row end the game: each side scores
# its stones plus the empty regions only it surrounds, and O adds 7.

Model : {
    board : Str,
    previous : Str,
    turn : Str,
    passes : U64,
    plays : U64,
    winner : Str,
    solo : Bool,
    captured_x : U64,
    captured_o : U64,
    notice : Str,
}

Game := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    if trimmed == "reset" or trimmed == "RESET" {
        { ..init(0), solo: model.solo }
    } else if trimmed == "solo" or trimmed == "cpu" or trimmed == "SOLO" {
        toggled = {
            ..model,
            solo: !model.solo,
            notice: if model.solo "Two players: O is human" else "Solo: CPU plays O. You are X",
        }
        cpu_reply(toggled)
    } else if trimmed == "next" or trimmed == "NEXT" {
        if model.winner != "" {
            { ..init(0), solo: model.solo, notice: "Fresh board. X to play" }
        } else {
            { ..model, notice: "Game in progress: pass twice to score it, or reset" }
        }
    } else if trimmed == "hint" or trimmed == "HINT" or trimmed == "?" {
        if model.winner != "" {
            { ..model, notice: "Game over. Send next for a fresh board" }
        } else {
            { ..model, notice: hint_text(model) }
        }
    } else if model.winner != "" {
        model
    } else if trimmed == "pass" or trimmed == "PASS" {
        cpu_reply(apply_pass(model))
    } else {
        moved = apply_point(model, move_of(trimmed))
        if moved.plays == model.plays {
            model
        } else {
            cpu_reply(moved)
        }
    }
}

## One pass for the side to move; the second pass in a row scores the game.
apply_pass : Model -> Model
apply_pass = |model| {
    passes = model.passes + 1
    plays = model.plays + 1
    if passes >= 2 {
        { ..model, previous: model.board, turn: "-", passes: passes, plays: plays, winner: final_winner(Str.to_utf8(model.board)), notice: "${model.turn} passes. Final score" }
    } else {
        { ..model, previous: model.board, turn: other(model.turn), passes: passes, plays: plays, notice: "${model.turn} passes" }
    }
}

## One stone for the side to move, or the unchanged model when illegal.
apply_point : Model, U64 -> Model
apply_point = |model, index| {
    cells = Str.to_utf8(model.board)
    placed = place(cells, Str.to_utf8(model.previous), index, mark_of(model.turn))
    if List.len(placed) == 0 {
        model
    } else {
        opponent = if model.turn == "X" o_mark else x_mark
        taken = count(cells, opponent) - count(placed, opponent)
        capture_note = if taken == 0 "" else ", captured ${taken.to_str()}"
        {
            ..model,
            board: bytes_to_str(placed, empty_board),
            previous: model.board,
            turn: other(model.turn),
            passes: 0,
            plays: model.plays + 1,
            captured_x: if model.turn == "X" model.captured_x + taken else model.captured_x,
            captured_o: if model.turn == "O" model.captured_o + taken else model.captured_o,
            notice: "${model.turn} played ${point_text(index)}${capture_note}",
        }
    }
}

point_text : U64 -> Str
point_text = |index| "${(index / 9).to_str()}${(index % 9).to_str()}"

## In solo mode the CPU answers at once as O: a real move while the board
## still has play in it, a pass when it is ahead and the human just passed
## or no legal point improves its position.
cpu_reply : Model -> Model
cpu_reply = |model|
    if !model.solo or model.winner != "" or model.turn != "O" {
        model
    } else {
        choice = best_point(model, o_mark)
        totals = score(Str.to_utf8(model.board))
        if choice.index > 80 or (model.passes >= 1 and totals.o >= totals.x) or (model.plays >= 70 and choice.value < 0) {
            passed = apply_pass(model)
            { ..passed, notice: "CPU ${passed.notice}" }
        } else {
            moved = apply_point(model, choice.index)
            { ..moved, notice: "CPU ${moved.notice}" }
        }
    }

hint_text : Model -> Str
hint_text = |model| {
    choice = best_point(model, mark_of(model.turn))
    if choice.index > 80 {
        "Hint: no legal point improves ${model.turn}; consider pass"
    } else {
        "Hint: ${model.turn} to ${point_text(choice.index)}"
    }
}

## The strongest legal point for `mark`: area-score swing first, then
## captures, saving and pressing groups in atari, liberties, and a small
## preference for the third and fourth lines over the edge. Filling a
## point ringed only by your own stones (your own eye) is penalised.
## Ties break deterministically by move count, so peers agree.
best_point : Model, U8 -> { index : U64, value : I64 }
best_point = |model, mark| {
    cells = Str.to_utf8(model.board)
    before = Str.to_utf8(model.previous)
    opponent = if mark == x_mark o_mark else x_mark
    base_diff = position_value(cells, mark) - position_value(cells, opponent)
    List.fold(
        indices(cells),
        { index: 255, value: -1000000 },
        |best, index| {
            placed = place(cells, before, index, mark)
            if List.len(placed) == 0 {
                best
            } else {
                diff = position_value(placed, mark) - position_value(placed, opponent)
                taken = (count(cells, opponent) - count(placed, opponent)).to_i64_wrap()
                own = group_of(placed, index)
                liberties = liberty_count(placed, own).to_i64_wrap()
                pressure = atari_pressure(cells, index, opponent).to_i64_wrap()
                rescue = atari_pressure(cells, index, mark).to_i64_wrap()
                own_eye = if List.all(neighbours(index), |n| cell_at(cells, n) == mark) -60 else 0
                self_atari = if liberties <= 1 and taken == 0 -45 else 0
                row = index / 9
                col = index % 9
                edge = if row == 0 or row == 8 or col == 0 or col == 8 -6 else if row == 1 or row == 7 or col == 1 or col == 7 2 else 5
                jitter = ((index * 37 + model.plays * 11) % 5).to_i64_wrap()
                value = (diff - base_diff) * 20 + taken * 55 + pressure * 18 + rescue * 14 + liberties * 3 + own_eye + self_atari + edge + jitter
                if value > best.value { index: index, value: value } else best
            }
        },
    )
}

## Stones plus small enclosed territory. Raw area score is useless as an
## evaluator early (one stone "claims" the whole empty board), so only
## empty regions of at most twelve points bordered solely by `mark` count.
position_value : List(U8), U8 -> I64
position_value = |cells, mark| {
    opponent = if mark == x_mark o_mark else x_mark
    regions = List.fold(
        indices(cells),
        { seen: [], total: 0 },
        |acc, i| {
            if cell_at(cells, i) != empty_cell or member(acc.seen, i) {
                acc
            } else {
                region = group_of(cells, i)
                seen = List.concat(acc.seen, region)
                if List.len(region) <= 12 and touches(cells, region, mark) and !touches(cells, region, opponent) {
                    { seen: seen, total: acc.total + List.len(region) }
                } else {
                    { seen: seen, total: acc.total }
                }
            }
        },
    )
    (count(cells, mark) + regions.total).to_i64_wrap()
}

## Distinct liberties of a group.
liberty_count : List(U8), List(U64) -> U64
liberty_count = |cells, points| {
    found = List.fold(
        points,
        [],
        |acc, point| List.fold(
            neighbours(point),
            acc,
            |seen, n| if cell_at(cells, n) == empty_cell and !member(seen, n) List.append(seen, n) else seen,
        ),
    )
    List.len(found)
}

## Stones of `colour` next to `index` whose group is down to one liberty:
## playing here captures them when they are the opponent's, and rescues
## them when they are your own.
atari_pressure : List(U8), U64, U8 -> U64
atari_pressure = |cells, index, colour| {
    List.fold(
        neighbours(index),
        { seen: [], total: 0 },
        |acc, n| {
            if cell_at(cells, n) != colour or member(acc.seen, n) {
                acc
            } else {
                chain = group_of(cells, n)
                seen = List.concat(acc.seen, chain)
                if liberty_count(cells, chain) <= 1 {
                    { seen: seen, total: acc.total + List.len(chain) }
                } else {
                    { seen: seen, total: acc.total }
                }
            }
        },
    ).total
}

## The board as nine rows of nine points, top row first, then the status
## line. Row r of the view is board row r and column c is board column c,
## so a pointer click at surface cell (c, r) names that point.
view : Model -> Str
view = |model| {
    cells = Str.to_utf8(model.board)
    totals = score(cells)
    mode = if model.solo "solo CPU=O" else "two-player"
    state = if model.winner != "" {
        result = if model.winner == "draw" "draw" else "winner=${model.winner}"
        "score X=${totals.x.to_str()} O=${totals.o.to_str()} ${result}"
    } else {
        "passes=${model.passes.to_str()} next=${model.turn} score X=${totals.x.to_str()} O=${totals.o.to_str()}"
    }
    notice_line = if model.notice == "" "" else "\n${model.notice}"
    "${rows_text(cells)}plays=${model.plays.to_str()} ${state} captures X=${model.captured_x.to_str()} O=${model.captured_o.to_str()} ${mode}${notice_line}"
}

## This program wants nothing from the host.
wants : Model -> Str
wants = |_model| "{}"

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

result_outcome : Model -> Str
result_outcome = |model| if model.winner != "" model.winner else "in_progress"

result_summary : Model -> Str
result_summary = |model| {
    totals = score(Str.to_utf8(model.board))
    points = "${totals.x.to_str()}-${totals.o.to_str()}"
    if model.winner == "draw" {
        "Draw at ${points} after ${model.plays.to_str()} moves"
    } else if model.winner != "" {
        "${model.winner} wins ${points} after ${model.plays.to_str()} moves"
    } else {
        "In progress (${model.plays.to_str()} moves)"
    }
}

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "board", value: RocJson.String(model.board) },
        { key: "turn", value: RocJson.String(model.turn) },
        { key: "passes", value: RocJson.Number(model.passes.to_str()) },
        { key: "plays", value: RocJson.Number(model.plays.to_str()) },
        { key: "winner", value: RocJson.String(model.winner) },
        { key: "solo", value: RocJson.Number(if model.solo "1" else "0") },
        { key: "captured_x", value: RocJson.Number(model.captured_x.to_str()) },
        { key: "captured_o", value: RocJson.Number(model.captured_o.to_str()) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("go") },
                { key: "result_kind", value: RocJson.String("match") },
                { key: "players", value: RocJson.Array([RocJson.String("X"), RocJson.String("O")]) },
                { key: "outcome", value: RocJson.String(result_outcome(model)) },
                { key: "summary", value: RocJson.String(result_summary(model)) },
            ]),
        },
    ]),
)

## A snapshot is the side to move ("X", "O", or "-" once the game is
## over), the passes in a row as one digit, the board, the board before the
## last move, then the move count. The winner follows from the board.
snapshot : Model -> Str
snapshot = |model| "${model.turn}${model.passes.to_str()}${model.board}${model.previous}${model.plays.to_str()};${if model.solo "1" else "0"};${model.captured_x.to_str()};${model.captured_o.to_str()};${model.notice}"

## A snapshot is only taken back if play could leave it: two boards of 81
## known points, every stone's group with a liberty, and a side to move
## with no more than one pass behind it, or "-" after two passes. Anything
## else restores a new game.
restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    turn = byte_str(bytes, 0)
    passes = byte_str(bytes, 1)
    points = indices(Str.to_utf8(empty_board))
    cells = List.map(points, |i| cell_at(bytes, 2 + i))
    before = List.map(points, |i| cell_at(bytes, 83 + i))
    tail = bytes_to_str(List.drop_first(bytes, 164), "")
    parts = Str.split_on(tail, ";")
    plays_text = match List.get(parts, 0) {
        Ok(text) => text
        Err(_) => ""
    }
    plays_ok = match U64.from_str(plays_text) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
    solo = match List.get(parts, 1) {
        Ok("1") => Bool.True
        _ => Bool.False
    }
    captured_x = match List.get(parts, 2) {
        Ok(text) => match U64.from_str(text) {
            Ok(n) => n
            Err(_) => 0
        }
        Err(_) => 0
    }
    captured_o = match List.get(parts, 3) {
        Ok(text) => match U64.from_str(text) {
            Ok(n) => n
            Err(_) => 0
        }
        Err(_) => 0
    }
    notice = match List.get(parts, 4) {
        Ok(text) => text
        Err(_) => ""
    }
    known = List.len(bytes) > 164 and List.all(List.concat(cells, before), |c| c == empty_cell or c == x_mark or c == o_mark)
    breathing = List.all(indices(cells), |i| cell_at(cells, i) == empty_cell or has_liberty(cells, group_of(cells, i)))
    turn_ok = if turn == "X" or turn == "O" {
        passes == "0" or passes == "1"
    } else {
        turn == "-" and passes == "2"
    }
    if !known or !breathing or !turn_ok or !plays_ok {
        init(0)
    } else {
        board = bytes_to_str(cells, empty_board)
        previous = bytes_to_str(before, empty_board)
        plays = match U64.from_str(plays_text) {
            Ok(n) => n
            Err(_) => 0
        }
        pass_count = if passes == "2" {
            2
        } else if passes == "1" {
            1
        } else {
            0
        }
        winner = if turn == "-" final_winner(cells) else ""
        { board: board, previous: previous, turn: turn, passes: pass_count, plays: plays, winner: winner, solo: solo, captured_x: captured_x, captured_o: captured_o, notice: notice }
    }
}

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "go attempted to encode an invalid or oversized JSON value"
}

bytes_to_str : List(U8), Str -> Str
bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) {
    Ok(text) => text
    Err(_) => fallback
}

## A non-negative integer field; 255 when absent or not a U64.

empty_cell : U8
empty_cell = 45 # '-'

x_mark : U8
x_mark = 88 # 'X'

o_mark : U8
o_mark = 79 # 'O'

mark_of : Str -> U8
mark_of = |turn| if turn == "O" o_mark else x_mark

other : Str -> Str
other = |turn| if turn == "X" "O" else "X"

byte_str : List(U8), U64 -> Str
byte_str = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => bytes_to_str([b], "")
        Err(_) => ""
    }

cell_at : List(U8), U64 -> U8
cell_at = |cells, index|
    match List.get(cells, index) {
        Ok(byte) => byte
        Err(_) => empty_cell
    }

count : List(U8), U8 -> U64
count = |cells, mark| List.len(List.keep_if(cells, |c| c == mark))

indices : List(U8) -> List(U64)
indices = |cells| List.map_with_index(cells, |_cell, index| index)

member : List(U64), U64 -> Bool
member = |list, x| !List.all(list, |y| y != x)

## The points next to `index`: up, down, left and right, inside the board.
neighbours : U64 -> List(U64)
neighbours = |index| {
    row = index / 9
    col = index % 9
    up = if row > 0 [index - 9] else []
    down = if row < 8 [index + 9] else []
    left = if col > 0 [index - 1] else []
    right = if col < 8 [index + 1] else []
    List.concat(List.concat(up, down), List.concat(left, right))
}

## Every point connected to `start` through points of the same colour,
## `start` included. Works for empty regions as well as stones.
group_of : List(U8), U64 -> List(U64)
group_of = |cells, start| explore(cells, cell_at(cells, start), [start], [start])

explore : List(U8), U8, List(U64), List(U64) -> List(U64)
explore = |cells, colour, stack, seen|
    match List.last(stack) {
        Err(_) => seen
        Ok(point) => {
            fresh = List.keep_if(neighbours(point), |n| cell_at(cells, n) == colour and !member(seen, n))
            explore(cells, colour, List.concat(List.drop_last(stack, 1), fresh), List.concat(seen, fresh))
        }
    }

touches : List(U8), List(U64), U8 -> Bool
touches = |cells, points, colour| !List.all(points, |p| List.all(neighbours(p), |n| cell_at(cells, n) != colour))

has_liberty : List(U8), List(U64) -> Bool
has_liberty = |cells, points| touches(cells, points, empty_cell)

set_points : List(U8), List(U64), U8 -> List(U8)
set_points = |cells, points, mark|
    List.fold(
        points,
        cells,
        |acc, index| match List.set(acc, index, mark) {
            Ok(updated) => updated
            Err(_) => acc
        },
    )

## The board after `mark` plays `index`, with any opponent groups it leaves
## without liberties taken off; empty when the move is illegal (an occupied
## or off-board point, suicide, or a ko recapture that recreates `before`).
place : List(U8), List(U8), U64, U8 -> List(U8)
place = |cells, before, index, mark|
    if index > 80 or cell_at(cells, index) != empty_cell {
        []
    } else {
        opponent = if mark == x_mark o_mark else x_mark
        stone = set_points(cells, [index], mark)
        captured = List.fold(
            neighbours(index),
            stone,
            |acc, n| {
                if cell_at(acc, n) == opponent {
                    chain = group_of(acc, n)
                    if has_liberty(acc, chain) acc else set_points(acc, chain, empty_cell)
                } else {
                    acc
                }
            },
        )
        if !has_liberty(captured, group_of(captured, index)) or captured == before {
            []
        } else {
            captured
        }
    }

## Area score: each side's stones plus the empty regions only its stones
## border; O adds the komi.
score : List(U8) -> { x : U64, o : U64 }
score = |cells| {
    regions = List.fold(
        indices(cells),
        { seen: [], x: 0, o: 0 },
        |acc, i| {
            if cell_at(cells, i) != empty_cell or member(acc.seen, i) {
                acc
            } else {
                region = group_of(cells, i)
                size = List.len(region)
                by_x = touches(cells, region, x_mark)
                by_o = touches(cells, region, o_mark)
                seen = List.concat(acc.seen, region)
                if by_x and !by_o {
                    { seen: seen, x: acc.x + size, o: acc.o }
                } else if by_o and !by_x {
                    { seen: seen, x: acc.x, o: acc.o + size }
                } else {
                    { seen: seen, x: acc.x, o: acc.o }
                }
            }
        },
    )
    { x: count(cells, x_mark) + regions.x, o: count(cells, o_mark) + regions.o + komi }
}

final_winner : List(U8) -> Str
final_winner = |cells| {
    totals = score(cells)
    if totals.x > totals.o {
        "X"
    } else if totals.o > totals.x {
        "O"
    } else {
        "draw"
    }
}

## A point as two digits "rc" (row then column, each 0-8) as a board
## index; 255 means "not a move".
parse_point : Str -> U64
parse_point = |ev| {
    bytes = Str.to_utf8(ev)
    if List.len(bytes) == 2 {
        row = digit_at(bytes, 0)
        col = digit_at(bytes, 1)
        if row <= 8 and col <= 8 row * 9 + col else 255
    } else {
        255
    }
}

digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(digit) => if digit >= 48 and digit <= 56 digit.to_u64() - 48 else 255
        Err(_) => 255
    }

## The point an input names: two digits "rc", or a pointer click on the
## board. 255 means "not a move".
move_of : Str -> U64
move_of = |ev| {
    point = parse_point(ev)
    if point <= 80 point else click_point(ev)
}

## A primary click on a board point plays it. `view` draws board row r as
## surface row r and column c as surface column c, so a click at (c, r)
## with c <= 8 and r <= 8 names point r * 9 + c. Only the click-classified
## primary `release` counts: the press before it, drags, long presses,
## other buttons, and clicks off the board are not moves.
click_point : Str -> U64
click_point = |ev| match RocJson.decode(ev) {
    Ok(doc) => {
        is_release = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release"
        is_click = is_release and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
        x = RocJson.get_number_u64_or(doc, "x", 255)
        y = RocJson.get_number_u64_or(doc, "y", 255)
        if is_click and y <= 8 and x <= 8 y * 9 + x else 255
    }
    Err(_) => 255
}

## Nine rows of nine points, each ending in a newline.
rows_text : List(U8) -> Str
rows_text = |cells| {
    bytes = List.fold(
        List.map_with_index(cells, |cell, index| { cell: cell, index: index }),
        [],
        |acc, entry| {
            with_cell = List.append(acc, entry.cell)
            if entry.index % 9 == 8 List.append(with_cell, 10) else with_cell
        },
    )
    bytes_to_str(bytes, "")
}

# --- expects ---------------------------------------------------------------

play : List(Str) -> Model
play = |moves| List.fold(moves, init(0), |m, mv| update(m, 1, mv))

expect List.len(Str.to_utf8(empty_board)) == 81
expect Str.contains(view(init(0)), "---------\n---------\nplays=0 passes=0 next=X")

# A stone that takes an opponent group's last liberty captures it.
expect {
    taken = play(["01", "00", "10"])
    taken.board == "-X-------X-----------------------------------------------------------------------" and taken.turn == "O" and taken.plays == 3
}

# Suicide is ignored: O cannot fill its own last liberty in the corner.
expect {
    boxed = play(["01", "88", "10"])
    update(boxed, 1, "00") == boxed
}

# Ko: X takes at 12; O may not retake at once, but may after playing
# elsewhere.
ko_fight : List(Str)
ko_fight = ["10", "02", "01", "22", "21", "13", "88", "11", "12"]

expect {
    taken = play(ko_fight)
    taken.board == "-XO------X-XO------XO-----------------------------------------------------------X" and update(taken, 1, "11") == taken
}
expect play(List.concat(ko_fight, ["77", "86", "11"])).board == "-XO------XO-O------XO-------------------------------------------------O-------X-X"

# Occupied points, off-board points and anything that is not a point are
# ignored.
expect update(play(["44"]), 1, "44") == play(["44"])
expect update(init(0), 1, "49") == init(0)
expect update(init(0), 1, "4") == init(0)
expect update(init(0), 1, "x") == init(0)
expect update(init(0), 1, "{not json") == init(0)

# Two passes in a row end the game, scored by area with komi.
expect {
    passed = play(["pass", "pass"])
    passed.winner == "O" and passed.turn == "-" and Str.contains(view(passed), "plays=2 score X=0 O=7 winner=O")
}
expect play(["pass", "44", "pass"]).winner == "" and play(["pass", "44", "pass"]).passes == 1

walls : Model
walls = play(List.concat(["04", "05", "14", "15", "24", "25", "34", "35", "44", "45", "54", "55", "64", "65", "74", "75", "84", "85"], ["pass", "pass"]))

expect walls.winner == "X" and walls.plays == 20 and walls.board == "----XO-------XO-------XO-------XO-------XO-------XO-------XO-------XO-------XO---"
expect Str.contains(view(walls), "\nplays=20 score X=45 O=43 winner=X")
expect update(walls, 1, "00") == walls
expect update(walls, 1, "reset") == init(0)
expect update(walls, 1, "  reset\n") == init(0)

opening : List(Str)
opening = ["45", "21", "57", "06", "11", "81", "15", "56", "08", "80", "35", "04", "17", "73", "71", "13", "43", "20", "52", "41", "03", "78", "58", "14", "27", "66", "67", "63", "05", "64"]

ending : List(Str)
ending = ["68", "46", "07", "31", "02", "74", "24", "40", "60", "26", "83", "23", "87", "48", "88", "33", "22", "37", "70", "25", "54", "72", "10", "61", "01", "76", "34", "65", "86", "82"]

long_game : Model
long_game = play(List.concat(opening, ending))

expect long_game.board == "-XXXOXOXXXX-OOX-X-OOXOXOOX--O-OXX-O-OO-X-XO-O--X-X-OXXXO-OOOOXXXXOOO-O-OOOOX--XXX" and long_game.turn == "X" and long_game.plays == 60

# Snapshots round-trip, and positions play could not leave restore a new
# game.
expect restore(snapshot(init(0))) == init(0)
expect restore(snapshot(play(ko_fight))) == play(ko_fight)
expect restore(snapshot(walls)) == walls
expect restore(snapshot(long_game)) == long_game
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect restore("X0${empty_board}${empty_board}") == init(0)
expect restore("-0${empty_board}${empty_board}0") == init(0)
expect restore("X2${empty_board}${empty_board}0") == init(0)
expect restore("X0XO-------O-----------------------------------------------------------------------${empty_board}2") == init(0)

expect Str.contains(records(walls), "\"result_kind\":\"match\"")
expect Str.contains(records(walls), "\"summary\":\"X wins 45-43 after 20 moves\"")
expect Str.contains(records(play(["44"])), "\"outcome\":\"in_progress\"")

## Pointer clicks: a click release on a point plays it; the press before
## it, slow releases and clicks off the board leave the game alone.
click_release = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
press_at = "{\"environment\":\"android\",\"event\":\"press\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":4,\"y\":4}"
slow_release = "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":300,\"is_click\":false,\"pointer_id\":0,\"type\":\"pointer\",\"x\":4,\"y\":4}"

expect update(init(0), 1, click_release("5", "2")) == play(["25"])
expect update(init(0), 1, press_at) == init(0)
expect update(init(0), 1, slow_release) == init(0)
expect update(init(0), 1, click_release("4", "9")) == init(0)
expect update(init(0), 1, click_release("9", "4")) == init(0)

# Resume from a mid-game checkpoint and finish with a mix of keyboard and
# pointer moves: the result matches the game played straight through.
expect {
    checkpoint = play(opening)
    restored = restore(snapshot(checkpoint))
    finished = List.fold(
        List.append(List.drop_last(ending, 1), click_release("2", "8")),
        restored,
        |m, mv| update(m, 1, mv),
    )
    restored == checkpoint and finished == long_game and records(finished) == records(long_game)
}

# Solo mode: the CPU answers as O at once, captures are tallied, and the
# live score is always on the status line.
expect {
    solo_game = play(["solo", "44"])
    solo_game.solo and solo_game.turn == "X" and solo_game.plays == 2 and count(Str.to_utf8(solo_game.board), o_mark) == 1
}
expect {
    capture_game = play(["01", "00", "10"])
    capture_game.captured_x == 1 and Str.contains(view(capture_game), "captures X=1 O=0")
}
expect Str.contains(view(init(0)), "score X=0 O=7")
expect Str.contains(update(init(0), 1, "hint").notice, "Hint: X to")
expect {
    finished = play(["pass", "pass"])
    fresh = update(finished, 1, "next")
    fresh.plays == 0 and fresh.winner == "" and fresh.turn == "X"
}
# The CPU takes a capture when one is on offer: X surrounds the corner,
# O to move in solo mode must not leave its stone to die quietly forever;
# over a short solo game O always replies and the game stays legal.
expect {
    solo_long = play(["solo", "44", "22", "66", "20", "02", "80", "08", "42", "64", "46", "60"])
    solo_long.turn == "X" and solo_long.plays == 22 and solo_long.winner == ""
}
expect restore(snapshot(play(["solo", "44", "22"]))) == play(["solo", "44", "22"])
