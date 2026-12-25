import lib.RocJson
import lib.RocText

# Arcade tic-tac-toe: a first-to-3 match of rounds.
#
# Each round is ordinary tic-tac-toe on a 9-character board. The round
# starter alternates (X starts round 1, O round 2, and so on); within a
# round the turn mark is the starter on even ply counts and the other mark
# on odd ones, so `update` is a pure function of (model, event) and any
# host replays it identically. Players send the cell they want (a digit
# 0-8 as a string), click it (a pointer click on row 0 of the view,
# #18751), send "n"/"enter"/"space" for the next round once a round is
# over, toggle the solo CPU opponent with "c" before the match starts, or
# send "reset" for a fresh match. Occupied cells, moves after a round
# ends, and moves outside the board are ignored. In CPU mode the human is
# X and the CPU is O; the CPU replies inside the same update (and opens
# the round itself when O starts), choosing deterministically: win, block,
# center, corners, edges — except on its blunder window, when
# (round + plays) % 4 == 0 at decision time and it plays the first empty
# cell instead. The view warns "CPU: wobbly" when the next CPU move would
# blunder, else "CPU: sharp".
#
# The first side to win 3 rounds is champion; draws score for neither.
# Snapshots are "T2" plus the board, the three score digits, the round
# digit, the starter, and the mode (D/C); a bare legacy 9-character board
# still restores as round 1 of a duo match. Impossible boards and match
# states restore to a fresh match instead of being trusted.

Model : {
    board : Str,
    plays : U64,
    winner : Str,
    x_wins : U64,
    o_wins : U64,
    draws : U64,
    round : U64,
    starter : Str,
    mode : Str,
    champion : Str,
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

## Field order: board, plays, winner, x_wins, o_wins, draws, round,
## starter, mode, champion.
build : Str, U64, Str, U64, U64, U64, U64, Str, Str, Str -> Model
build = |board, plays, winner, x_wins, o_wins, draws, round, starter, mode, champion| {
    board: board,
    plays: plays,
    winner: winner,
    x_wins: x_wins,
    o_wins: o_wins,
    draws: draws,
    round: round,
    starter: starter,
    mode: mode,
    champion: champion,
}

init : U64 -> Model
init = |_seed| build("---------", 0, "", 0, 0, 0, 1, "X", "duo", "")

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    if trimmed == "reset" or trimmed == "RESET" {
        init(0)
    } else if is_next_round(trimmed) and round_over(model) and model.champion == "" {
        next_round(model)
    } else if is_mode_toggle(trimmed) and model.round == 1 and model.plays == 0 and model.x_wins == 0 and model.o_wins == 0 and model.draws == 0 {
        toggle_mode(model)
    } else {
        cell = move_of(trimmed)
        if cell > 8 or round_over(model) or model.champion != "" {
            model
        } else if model.mode == "cpu" and turn_mark(model) != "X" {
            # The human is X; a digit on the CPU's turn is not a move.
            # (Only reachable from a restored snapshot: in live play the
            # CPU always replies inside the update that hands it the turn.)
            model
        } else {
            after = apply_move(model, cell)
            if after == model {
                model
            } else if model.mode == "cpu" and !round_over(after) {
                cpu_move(after)
            } else {
                after
            }
        }
    }
}

is_next_round : Str -> Bool
is_next_round = |ev| ev == "n" or ev == "N" or ev == "enter" or ev == "space"

is_mode_toggle : Str -> Bool
is_mode_toggle = |ev| ev == "c" or ev == "C"

## Place the turn mark on `cell`, scoring the round exactly once if this
## move ends it (a winning line, or the ninth play for a draw) and
## crowning the champion when a score reaches 3. Illegal moves — off the
## board, occupied, or after the round has ended — return the model
## unchanged, so a round can never be scored twice.
apply_move : Model, U64 -> Model
apply_move = |model, cell| {
    cells = Str.to_utf8(model.board)
    if round_over(model) or cell > 8 or cell_at(cells, cell) != empty_cell {
        model
    } else {
        mark = if turn_mark(model) == "X" x_mark else o_mark
        match List.set(cells, cell, mark) {
            Ok(updated) => {
                next_plays = model.plays + 1
                next_winner = winner_of(updated)
                next_x_wins = if next_winner == "X" model.x_wins + 1 else model.x_wins
                next_o_wins = if next_winner == "O" model.o_wins + 1 else model.o_wins
                next_draws = if next_winner == "" and next_plays >= 9 model.draws + 1 else model.draws
                next_champion = if next_x_wins >= 3 "X" else if next_o_wins >= 3 "O" else model.champion
                build(bytes_to_str(updated, "---------"), next_plays, next_winner, next_x_wins, next_o_wins, next_draws, model.round, model.starter, model.mode, next_champion)
            }
            Err(_) => model
        }
    }
}

## Clear the board for the next round, flip the starter, and — in CPU
## mode when O starts — let the CPU make its opening move immediately.
next_round : Model -> Model
next_round = |model| {
    flipped = other_mark(model.starter)
    base = build("---------", 0, "", model.x_wins, model.o_wins, model.draws, model.round + 1, flipped, model.mode, "")
    if model.mode == "cpu" and flipped == "O" cpu_move(base) else base
}

toggle_mode : Model -> Model
toggle_mode = |model| {
    new_mode = if model.mode == "cpu" "duo" else "cpu"
    build(model.board, model.plays, model.winner, model.x_wins, model.o_wins, model.draws, model.round, model.starter, new_mode, model.champion)
}

## The CPU (O) moves now: deterministically, win first, then block X's
## winning move, then center, corners, edges — unless this decision lands
## on the blunder window, when it plays the first empty cell instead.
cpu_move : Model -> Model
cpu_move = |model| {
    cell = cpu_cell(model)
    if cell <= 8 apply_move(model, cell) else model
}

cpu_cell : Model -> U64
cpu_cell = |model| {
    cells = Str.to_utf8(model.board)
    if cpu_blunder_at(model, model.plays) {
        first_empty(cells, 0)
    } else {
        winning = find_winning(cells, o_mark, 0)
        blocking = find_winning(cells, x_mark, 0)
        preferred = first_empty_priority(cells, 0)
        if winning <= 8 winning else if blocking <= 8 blocking else preferred
    }
}

cpu_blunder_at : Model, U64 -> Bool
cpu_blunder_at = |model, decision_plays| (model.round + decision_plays) % 4 == 0

## Would the CPU's next move blunder? If it is O's turn the decision is
## now; otherwise the human move first raises the ply count by one.
cpu_next_blunder : Model -> Bool
cpu_next_blunder = |model| {
    decision_plays = if turn_mark(model) == "O" model.plays else model.plays + 1
    cpu_blunder_at(model, decision_plays)
}

view : Model -> Str
view = |model| {
    cells = Str.to_utf8(model.board)
    state = if model.winner != "" {
        "winner=${model.winner}"
    } else if model.plays >= 9 {
        "draw"
    } else {
        "next=${turn_mark(model)}"
    }
    line1 = "${model.board}  plays=${model.plays.to_str()} ${state}"
    row0 = grid_row(cells, model.winner, 0)
    row1 = grid_row(cells, model.winner, 3)
    row2 = grid_row(cells, model.winner, 6)
    match_line = "MATCH X ${model.x_wins.to_str()} - ${model.o_wins.to_str()} O  draws ${model.draws.to_str()}  round ${model.round.to_str()}  first to 3  mode ${model.mode}"
    cpu_label = if cpu_next_blunder(model) "wobbly" else "sharp"
    status = if model.champion != "" {
        "Champion ${model.champion}! reset for a new match"
    } else if model.winner != "" {
        "Round to ${model.winner} — N for next round"
    } else if model.plays >= 9 {
        "Round drawn — N for next round"
    } else if model.mode == "cpu" {
        "0-8 or click to move  C cpu/duo (before match)  CPU: ${cpu_label}"
    } else {
        "0-8 or click to move  C cpu/duo (before match)"
    }
    "${line1}\n${row0}\n${row1}\n${row2}\n${match_line}\n${status}"
}

## One rendered board row, e.g. "X | O | -". Winning-line cells are
## lowercased (x/o) once the round has a winner.
grid_row : List(U8), Str, U64 -> Str
grid_row = |cells, winner, start|
    "${cell_display(cells, winner, start)} | ${cell_display(cells, winner, start + 1)} | ${cell_display(cells, winner, start + 2)}"

cell_display : List(U8), Str, U64 -> Str
cell_display = |cells, winner, index| {
    cell = cell_at(cells, index)
    if cell == empty_cell {
        "-"
    } else if winner != "" and winning_cell(cells, winner, index) {
        if cell == x_mark "x" else "o"
    } else if cell == x_mark {
        "X"
    } else {
        "O"
    }
}

## This program wants nothing from the host.
wants : Model -> Str
wants = |_model| "{}"

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

result_outcome : Model -> Str
result_outcome = |model|
    if model.champion != "" {
        model.champion
    } else if model.winner != "" {
        model.winner
    } else if model.plays >= 9 {
        "draw"
    } else {
        "in_progress"
    }

result_summary : Model -> Str
result_summary = |model|
    if model.champion != "" {
        "Champion ${model.champion} wins the match ${model.x_wins.to_str()}-${model.o_wins.to_str()} (draws ${model.draws.to_str()}, round ${model.round.to_str()})"
    } else if model.winner != "" {
        "${model.winner} takes round ${model.round.to_str()}; match X ${model.x_wins.to_str()} - ${model.o_wins.to_str()} O, draws ${model.draws.to_str()}"
    } else if model.plays >= 9 {
        "Round ${model.round.to_str()} drawn; match X ${model.x_wins.to_str()} - ${model.o_wins.to_str()} O, draws ${model.draws.to_str()}"
    } else {
        "Round ${model.round.to_str()} in progress (${model.plays.to_str()} plays); match X ${model.x_wins.to_str()} - ${model.o_wins.to_str()} O, draws ${model.draws.to_str()}, mode ${model.mode}"
    }

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "board", value: RocJson.String(model.board) },
        { key: "plays", value: RocJson.Number(model.plays.to_str()) },
        { key: "winner", value: RocJson.String(model.winner) },
        { key: "x_wins", value: RocJson.Number(model.x_wins.to_str()) },
        { key: "o_wins", value: RocJson.Number(model.o_wins.to_str()) },
        { key: "draws", value: RocJson.Number(model.draws.to_str()) },
        { key: "round", value: RocJson.Number(model.round.to_str()) },
        { key: "mode", value: RocJson.String(model.mode) },
        { key: "champion", value: RocJson.String(model.champion) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("tic-tac-toe") },
                { key: "result_kind", value: RocJson.String("match") },
                { key: "players", value: RocJson.Array([RocJson.String("X"), RocJson.String("O")]) },
                { key: "outcome", value: RocJson.String(result_outcome(model)) },
                { key: "score", value: RocJson.Number(model.x_wins.to_str()) },
                { key: "summary", value: RocJson.String(result_summary(model)) },
            ]),
        },
    ]),
)

## "T2" + board(9) + x_wins + o_wins + draws + round (one digit each) +
## starter (X/O) + mode (D duo / C cpu). Scores cap at 3 by the match
## rules; a match that somehow runs past round 9 or 9 draws snapshots to
## a longer string that restore rejects back to a fresh match.
snapshot : Model -> Str
snapshot = |model| {
    mode_char = if model.mode == "cpu" "C" else "D"
    "T2${model.board}${model.x_wins.to_str()}${model.o_wins.to_str()}${model.draws.to_str()}${model.round.to_str()}${model.starter}${mode_char}"
}

## A T2 snapshot restores only if it describes a reachable match state:
## exact length and prefix, a legal board whose mark counts fit the
## starter and ply count, at most one side holding a line, scores within
## the first-to-3 cap (never both 3), round 1-9, and scores plus draws
## accounting for every finished round (round - 1 while a round is in
## progress, round once it is over). The champion is derived from a
## score of 3, and the restored model must snapshot back to the exact
## input text. A bare legacy 9-character board restores as round 1 of a
## duo match, scoring its winner or draw. Anything else — malformed or
## impossible — is a fresh match.
restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len == 9 {
        restore_legacy(bytes)
    } else if len == 17 {
        restore_t2(text, bytes)
    } else {
        init(0)
    }
}

restore_legacy : List(U8) -> Model
restore_legacy = |cells|
    if !board_ok(cells, "X") {
        init(0)
    } else {
        win = winner_of(cells)
        marks = count_mark(cells, x_mark) + count_mark(cells, o_mark)
        x_wins = if win == "X" 1 else 0
        o_wins = if win == "O" 1 else 0
        draws = if win == "" and marks >= 9 1 else 0
        build(bytes_to_str(cells, "---------"), marks, win, x_wins, o_wins, draws, 1, "X", "duo", "")
    }

restore_t2 : Str, List(U8) -> Model
restore_t2 = |text, bytes| {
    cells = snapshot_board_cells(bytes)
    x_wins = digit_at(bytes, 11)
    o_wins = digit_at(bytes, 12)
    draws = digit_at(bytes, 13)
    round = digit_at(bytes, 14)
    starter_byte = cell_at(bytes, 15)
    starter = if starter_byte == x_mark "X" else if starter_byte == o_mark "O" else ""
    mode_byte = cell_at(bytes, 16)
    mode = if mode_byte == 68 "duo" else if mode_byte == 67 "cpu" else ""
    win = winner_of(cells)
    marks = count_mark(cells, x_mark) + count_mark(cells, o_mark)
    over = win != "" or marks >= 9
    finished_rounds = x_wins + o_wins + draws
    # In progress: finished == round - 1. Over: finished == round.
    # Written without subtraction so a round digit of 0 cannot underflow.
    equation_ok = if over finished_rounds == round else finished_rounds + 1 == round
    prefix_ok = cell_at(bytes, 0) == 84 and cell_at(bytes, 1) == 50
    shape_ok = prefix_ok and starter != "" and mode != ""
    digits_ok = x_wins <= 3 and o_wins <= 3 and draws <= 9 and round >= 1 and round <= 9
    match_ok = !(x_wins == 3 and o_wins == 3) and equation_ok
    if shape_ok and digits_ok and match_ok and board_ok(cells, starter) {
        champion = if x_wins == 3 "X" else if o_wins == 3 "O" else ""
        restored = build(bytes_to_str(cells, "---------"), marks, win, x_wins, o_wins, draws, round, starter, mode, champion)
        if snapshot(restored) == text restored else init(0)
    } else {
        init(0)
    }
}

## The nine board bytes of a T2 snapshot (positions 2-10).
snapshot_board_cells : List(U8) -> List(U8)
snapshot_board_cells = |bytes|
    [cell_at(bytes, 2), cell_at(bytes, 3), cell_at(bytes, 4), cell_at(bytes, 5), cell_at(bytes, 6), cell_at(bytes, 7), cell_at(bytes, 8), cell_at(bytes, 9), cell_at(bytes, 10)]

## A single decimal digit at `index`; 255 when the byte is not a digit.
digit_at : List(U8), U64 -> U64
digit_at = |bytes, index| {
    byte = cell_at(bytes, index)
    if byte >= 48 and byte <= 57 byte.to_u64() - 48 else 255
}

## A board that could occur in a round started by `starter`: nine cells
## of X/O/-, mark counts matching the starter moving first (starter has
## ceil(plays/2) marks, the other floor(plays/2)), and at most one side
## holding a winning line.
board_ok : List(U8), Str -> Bool
board_ok = |cells, starter| {
    shape_ok = List.len(cells) == 9 and List.all(cells, |c| c == empty_cell or c == x_mark or c == o_mark)
    lines_ok = !(side_has_line(cells, x_mark) and side_has_line(cells, o_mark))
    shape_ok and lines_ok and counts_consistent(cells, starter)
}

counts_consistent : List(U8), Str -> Bool
counts_consistent = |cells, starter| {
    starter_count = count_mark(cells, byte_of_mark(starter))
    other_count = count_mark(cells, byte_of_mark(other_mark(starter)))
    plays = starter_count + other_count
    if plays % 2 == 0 starter_count == other_count else starter_count == other_count + 1
}

count_mark : List(U8), U8 -> U64
count_mark = |cells, mark| List.len(List.keep_if(cells, |cell| cell == mark))

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "tic-tac-toe attempted to encode an invalid or oversized JSON value"
}

bytes_to_str : List(U8), Str -> Str
bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) {
    Ok(text) => text
    Err(_) => fallback
}

empty_cell : U8
empty_cell = 45 # '-'

x_mark : U8
x_mark = 88 # 'X'

o_mark : U8
o_mark = 79 # 'O'

other_mark : Str -> Str
other_mark = |mark| if mark == "X" "O" else "X"

byte_of_mark : Str -> U8
byte_of_mark = |mark| if mark == "X" x_mark else o_mark

## The mark to move: the starter on even ply counts, the other mark on
## odd ones.
turn_mark : Model -> Str
turn_mark = |model| if model.plays % 2 == 0 model.starter else other_mark(model.starter)

round_over : Model -> Bool
round_over = |model| model.winner != "" or model.plays >= 9

## A cell digit "0".."8" as a cell index; 255 means "not a move".
parse_cell = |ev| {
    bytes = Str.to_utf8(ev)
    if List.len(bytes) == 1 {
        match List.first(bytes) {
            Ok(digit) => if digit >= 48 and digit <= 56 digit.to_u64() - 48 else 255
            Err(_) => 255
        }
    } else {
        255
    }
}

## The cell an input names: a digit "0".."8", or a pointer click on the
## board. 255 means "not a move".
move_of : Str -> U64
move_of = |ev| {
    digit = parse_cell(ev)
    if digit <= 8 digit else click_cell(ev)
}

## A primary click on the rendered board plays the cell under it (#18751).
## `view` draws the nine cells as columns 0-8 of row 0, and pointer
## coordinates are surface cells, so column x of row 0 is cell x. Only the
## click-classified primary `release` counts: the press before it, drags,
## long presses, other buttons, and clicks off the board are not moves.
click_cell : Str -> U64
click_cell = |ev| match RocJson.decode(ev) {
    Ok(doc) => {
        is_release = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release"
        is_click = is_release and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
        x = RocJson.get_number_u64_or(doc, "x", 255)
        y = RocJson.get_number_u64_or(doc, "y", 255)
        if is_click and y == 0 and x <= 8 x else 255
    }
    Err(_) => 255
}

cell_at = |cells, index|
    match List.get(cells, index) {
        Ok(byte) => byte
        Err(_) => empty_cell
    }

mark_name = |cell| if cell == x_mark "X" else "O"

has_line = |cells, a, b, c| {
    cell = cell_at(cells, a)
    cell != empty_cell and cell == cell_at(cells, b) and cell == cell_at(cells, c)
}

## All three cells hold `mark`.
line_is : List(U8), U8, U64, U64, U64 -> Bool
line_is = |cells, mark, a, b, c|
    cell_at(cells, a) == mark and cell_at(cells, b) == mark and cell_at(cells, c) == mark

side_has_line : List(U8), U8 -> Bool
side_has_line = |cells, mark| {
    rows = line_is(cells, mark, 0, 1, 2) or line_is(cells, mark, 3, 4, 5) or line_is(cells, mark, 6, 7, 8)
    cols = line_is(cells, mark, 0, 3, 6) or line_is(cells, mark, 1, 4, 7) or line_is(cells, mark, 2, 5, 8)
    diags = line_is(cells, mark, 0, 4, 8) or line_is(cells, mark, 2, 4, 6)
    rows or cols or diags
}

## Is `index` part of a completed line for `winner`?
winning_cell : List(U8), Str, U64 -> Bool
winning_cell = |cells, winner, index| {
    mark = byte_of_mark(winner)
    top = index <= 2 and line_is(cells, mark, 0, 1, 2)
    middle = index >= 3 and index <= 5 and line_is(cells, mark, 3, 4, 5)
    bottom = index >= 6 and line_is(cells, mark, 6, 7, 8)
    left = (index == 0 or index == 3 or index == 6) and line_is(cells, mark, 0, 3, 6)
    center_col = (index == 1 or index == 4 or index == 7) and line_is(cells, mark, 1, 4, 7)
    right = (index == 2 or index == 5 or index == 8) and line_is(cells, mark, 2, 5, 8)
    diag = (index == 0 or index == 4 or index == 8) and line_is(cells, mark, 0, 4, 8)
    anti = (index == 2 or index == 4 or index == 6) and line_is(cells, mark, 2, 4, 6)
    top or middle or bottom or left or center_col or right or diag or anti
}

winner_of = |cells|
    if has_line(cells, 0, 1, 2) mark_name(cell_at(cells, 0))
    else if has_line(cells, 3, 4, 5) mark_name(cell_at(cells, 3))
    else if has_line(cells, 6, 7, 8) mark_name(cell_at(cells, 6))
    else if has_line(cells, 0, 3, 6) mark_name(cell_at(cells, 0))
    else if has_line(cells, 1, 4, 7) mark_name(cell_at(cells, 1))
    else if has_line(cells, 2, 5, 8) mark_name(cell_at(cells, 2))
    else if has_line(cells, 0, 4, 8) mark_name(cell_at(cells, 0))
    else if has_line(cells, 2, 4, 6) mark_name(cell_at(cells, 2))
    else ""

## The first empty cell at or after `index`; 255 when the board is full.
first_empty : List(U8), U64 -> U64
first_empty = |cells, index|
    if index > 8 {
        255
    } else if cell_at(cells, index) == empty_cell {
        index
    } else {
        first_empty(cells, index + 1)
    }

## The first empty cell (scanning 0-8) where placing `mark` completes a
## line; 255 when there is none. Used for the CPU's winning move (mark O)
## and its block (mark X).
find_winning : List(U8), U8, U64 -> U64
find_winning = |cells, mark, index|
    if index > 8 {
        255
    } else if cell_at(cells, index) != empty_cell {
        find_winning(cells, mark, index + 1)
    } else {
        match List.set(cells, index, mark) {
            Ok(updated) => if side_has_line(updated, mark) index else find_winning(cells, mark, index + 1)
            Err(_) => find_winning(cells, mark, index + 1)
        }
    }

## The first empty cell in CPU preference order: center, corners, edges.
first_empty_priority : List(U8), U64 -> U64
first_empty_priority = |cells, index| {
    priority = [4, 0, 2, 6, 8, 1, 3, 5, 7]
    match List.get(priority, index) {
        Ok(cell) => if cell_at(cells, cell) == empty_cell cell else first_empty_priority(cells, index + 1)
        Err(_) => 255
    }
}

# --- expects ---------------------------------------------------------------

expect init(0).board == "---------" and init(0).round == 1 and init(0).starter == "X" and init(0).mode == "duo" and init(0).champion == ""
expect update(init(0), 1, "0").board == "X--------"
expect restore(snapshot(update(init(0), 1, "4"))).plays == 1

win_seq : Model
win_seq = List.fold(["0", "3", "1", "4", "2"], init(0), |m, mv| update(m, 1, mv))

expect win_seq.winner == "X" and win_seq.plays == 5 and win_seq.board == "XXXOO----" and win_seq.x_wins == 1 and win_seq.champion == ""
expect update(win_seq, 1, "5").plays == 5
expect update(win_seq, 1, "reset") == init(0)
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect Str.contains(records(win_seq), "\"result_kind\":\"match\"")
expect Str.contains(records(win_seq), "\"outcome\":\"X\"")
expect view(win_seq) == "XXXOO----  plays=5 winner=X\nx | x | x\nO | O | -\n- | - | -\nMATCH X 1 - 0 O  draws 0  round 1  first to 3  mode duo\nRound to X — N for next round"

# Next round: the starter flips to O, so O moves first.
round2_open : Model
round2_open = update(update(win_seq, 1, "n"), 1, "4")

expect {
    after_n = update(win_seq, 1, "n")
    after_n.board == "---------"
    and after_n.plays == 0
    and after_n.winner == ""
    and after_n.round == 2
    and after_n.starter == "O"
    and round2_open.board == "----O----"
    and update(win_seq, 1, "enter").round == 2
}

# A drawn round scores a draw, and "space" also starts the next round.
draw_seq : Model
draw_seq = List.fold(["0", "1", "2", "4", "3", "5", "7", "6", "8"], init(0), |m, mv| update(m, 1, mv))

expect draw_seq.winner == "" and draw_seq.plays == 9 and draw_seq.board == "XOXXOOOXX" and draw_seq.draws == 1 and update(draw_seq, 1, "space").starter == "O"

# Champion: X takes three rounds. Round 1 (X starts): 0,3,1,4,2 wins the
# top row. Round 2 (O starts): O3 X0 O4 X1 O6 X2 still wins the top row
# for X. Round 3 (X starts) repeats round 1 and reaches 3 wins.
champion_seq : Model
champion_seq = List.fold(["0", "3", "1", "4", "2", "n", "3", "0", "4", "1", "6", "2", "n", "0", "3", "1", "4", "2"], init(0), |m, mv| update(m, 1, mv))

expect champion_seq.champion == "X" and champion_seq.x_wins == 3 and champion_seq.o_wins == 0 and champion_seq.round == 3 and update(champion_seq, 1, "n") == champion_seq and Str.contains(records(champion_seq), "\"champion\":\"X\"") and Str.contains(records(champion_seq), "\"score\":3") and Str.contains(view(champion_seq), "Champion X! reset for a new match")

# CPU mode: "c" toggles before the match (and back), the human takes the
# center, and the sharp CPU replies in the first corner. The toggle is
# refused once play has started.
expect {
    cpu = update(init(0), 1, "c")
    played = update(cpu, 1, "4")
    cpu.mode == "cpu"
    and update(cpu, 1, "C").mode == "duo"
    and played.board == "O---X----"
    and played.plays == 2
    and Str.contains(view(cpu), "CPU: sharp")
    and update(update(init(0), 1, "0"), 1, "c").mode == "duo"
}

# Blunder window: after the center exchange the next CPU decision is at
# round 1, plays 3, and (1 + 3) % 4 == 0, so the view warns "wobbly" and
# the CPU plays the first empty cell (1) instead of a preferred corner.
cpu_center : Model
cpu_center = update(update(init(0), 1, "c"), 1, "4")

expect Str.contains(view(cpu_center), "CPU: wobbly") and update(cpu_center, 1, "8").board == "OO--X---X" and update(cpu_center, 1, "8").plays == 4

# CPU block: restore a round-2 CPU position (O started, X to move, X
# already up 1-0), play X at 1 to threaten the top row, and the sharp
# CPU (decision at round 2, plays 4) blocks at 2.
expect {
    restored = restore("T2X---O---O1002OC")
    blocked = update(restored, 1, "1")
    cpu_next = update(restore("T2XXXOO----1001XC"), 1, "n")
    restored.mode == "cpu"
    and restored.starter == "O"
    and restored.plays == 3
    and blocked.board == "XXO-O---O"
    and blocked.plays == 5
    and cpu_next.round == 2
    and cpu_next.board == "----O----"
    and cpu_next.plays == 1
}

# Snapshot roundtrip mid-match, with the exact T2 text pinned.
expect snapshot(round2_open) == "T2----O----1002OD" and restore(snapshot(round2_open)) == round2_open

# Legacy 9-character boards restore as round 1 of a duo match, scoring
# the winner or the draw.
expect {
    x_legacy = restore("XXXOO----")
    o_legacy = restore("OOOXX-X--")
    draw_legacy = restore("XOXXOOOXX")
    x_legacy.winner == "X"
    and x_legacy.x_wins == 1
    and x_legacy.round == 1
    and x_legacy.mode == "duo"
    and x_legacy.starter == "X"
    and x_legacy.champion == ""
    and o_legacy.winner == "O"
    and o_legacy.o_wins == 1
    and draw_legacy.draws == 1
    and draw_legacy.plays == 9
    and restore("---------") == init(0)
}

# Impossible boards and match states restore to a fresh match: both
# sides holding a line, mark counts no starter could produce, both
# scores at 3, and scores that do not account for the finished rounds.
expect restore("XXXOOO---") == init(0) and restore("XX-------") == init(0) and restore("T2OOOXX----3306OD") == init(0) and restore("T2---------1001XD") == init(0)

## Pointer clicks (#18751): the click release on a board cell plays it, the
## press before it and any click off the board leave the game unchanged.
click_release = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
press_at = "{\"environment\":\"android\",\"event\":\"press\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":4,\"y\":0}"
slow_release = "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":300,\"is_click\":false,\"pointer_id\":0,\"type\":\"pointer\",\"x\":4,\"y\":0}"

expect update(init(0), 1, click_release("4", "0")).board == "----X----"
expect update(update(init(0), 1, click_release("4", "0")), 2, click_release("0", "0")).board == "O---X----"
expect update(init(0), 1, press_at) == init(0)
expect update(init(0), 1, slow_release) == init(0)
expect update(init(0), 1, click_release("1", "1")) == init(0)
expect update(init(0), 1, click_release("9", "0")) == init(0)
expect update(init(0), 1, "{not json") == init(0)

# Resume the turn-taking starter from a two-ply checkpoint and mix
# keyboard/pointer events. Replaying an occupied cell cannot spend a turn.
# Line 1 of the view keeps its exact legacy format for click row 0.
expect {
    first = update(init(0), 11, "0")
    checkpoint = update(first, 22, click_release("3", "0"))
    restored = restore(snapshot(checkpoint))
    rejected = update(restored, 11, click_release("3", "0"))
    third = update(rejected, 11, "1")
    fourth = update(third, 22, "4")
    finished = update(fourth, 11, click_release("2", "0"))
    Str.contains(view(restored), "X--O-----  plays=2 next=X\n")
    and rejected == restored
    and finished.board == "XXXOO----"
    and finished.plays == 5
    and records(finished) == records(win_seq)
}
