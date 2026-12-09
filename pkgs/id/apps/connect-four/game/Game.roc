import lib.RocJson

# A two-player Connect Four game.
#
# State is a 42-character board string (six rows of seven, top row first),
# the ply count, and the winner. The turn is the ply parity, so `update` is
# a pure function of (model, event) and any host replays it identically.
# Players send the column they want (a digit 0-6 as a string), click a
# column on the rendered board, or send "reset". A piece drops to the
# lowest empty row of its column; full columns, moves after a win, and
# moves outside the board are ignored.

Model : {
    board : Str,
    plays : U64,
    winner : Str,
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

empty_board : Str
empty_board = "------------------------------------------"

init : U64 -> Model
init = |_seed| { board: empty_board, plays: 0, winner: "" }

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    trimmed = trim_ascii(ev)
    if trimmed == "reset" or trimmed == "RESET" {
        init(0)
    } else {
        column = move_of(trimmed)
        if model.winner != "" or column > 6 {
            model
        } else {
            cells = Str.to_utf8(model.board)
            index = drop_index(cells, column)
            if index > 41 {
                model
            } else {
                mark = if model.plays % 2 == 0 x_mark else o_mark
                match List.set(cells, index, mark) {
                    Ok(updated) => {
                        next_winner = winner_of(updated)
                        next_board = bytes_to_str(updated, empty_board)
                        { board: next_board, plays: model.plays + 1, winner: next_winner }
                    }
                    Err(_) => model
                }
            }
        }
    }
}

## The board as six rows of seven cells, top row first, then the status
## line. Row r of the view is board row r and column c is board column c,
## so a pointer click at surface cell (c, r) names column c.
view : Model -> Str
view = |model| {
    state = if model.winner != "" {
        "winner=${model.winner}"
    } else if model.plays >= 42 {
        "draw"
    } else {
        turn = if model.plays % 2 == 0 "X" else "O"
        "next=${turn}"
    }
    rows = rows_text(Str.to_utf8(model.board))
    "${rows}plays=${model.plays.to_str()} ${state}"
}

## This program wants nothing from the host.
wants : Model -> Str
wants = |_model| "{}"

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

result_outcome : Model -> Str
result_outcome = |model|
    if model.winner != "" {
        model.winner
    } else if model.plays >= 42 {
        "draw"
    } else {
        "in_progress"
    }

result_summary : Model -> Str
result_summary = |model|
    if model.winner != "" {
        "${model.winner} wins in ${model.plays.to_str()} plays"
    } else if model.plays >= 42 {
        "Draw after 42 plays"
    } else {
        "In progress (${model.plays.to_str()} plays)"
    }

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "board", value: RocJson.String(model.board) },
        { key: "plays", value: RocJson.Number(model.plays.to_str()) },
        { key: "winner", value: RocJson.String(model.winner) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("connect-four") },
                { key: "result_kind", value: RocJson.String("match") },
                { key: "players", value: RocJson.Array([RocJson.String("X"), RocJson.String("O")]) },
                { key: "outcome", value: RocJson.String(result_outcome(model)) },
                { key: "summary", value: RocJson.String(result_summary(model)) },
            ]),
        },
    ]),
)

## The board is the whole state: the ply count is the number of pieces on
## it and the winner follows from its lines, so nothing else is stored.
snapshot : Model -> Str
snapshot = |model| model.board

## A snapshot is only taken back if it is a board play could reach: 42
## known cells, no piece floating over an empty cell, and X never behind
## O or more than one piece ahead. Anything else restores a new game.
restore : Str -> Model
restore = |board| {
    cells = Str.to_utf8(board)
    known = List.len(cells) == 42 and List.all(cells, |c| c == empty_cell or c == x_mark or c == o_mark)
    xs = List.len(List.keep_if(cells, |c| c == x_mark))
    os = List.len(List.keep_if(cells, |c| c == o_mark))
    if !known or !settled(cells) or !(xs == os or xs == os + 1) {
        init(0)
    } else {
        restored_board = bytes_to_str(cells, empty_board)
        { board: restored_board, plays: xs + os, winner: winner_of(cells) }
    }
}

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "connect-four attempted to encode an invalid or oversized JSON value"
}

bytes_to_str : List(U8), Str -> Str
bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) {
    Ok(text) => text
    Err(_) => fallback
}

trim_ascii : Str -> Str
trim_ascii = |text| {
    bytes = Str.to_utf8(text)
    trimmed = trim_end(trim_start(bytes))
    bytes_to_str(trimmed, "")
}

trim_start : List(U8) -> List(U8)
trim_start = |bytes| match List.first(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_start(List.drop_first(bytes, 1)) } else { bytes }
    Err(_) => []
}

trim_end : List(U8) -> List(U8)
trim_end = |bytes| match List.last(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_end(List.drop_last(bytes, 1)) } else { bytes }
    Err(_) => []
}

empty_cell : U8
empty_cell = 45 # '-'

x_mark : U8
x_mark = 88 # 'X'

o_mark : U8
o_mark = 79 # 'O'

## A column digit "0".."6" as a column index; 255 means "not a move".
parse_column = |ev| {
    bytes = Str.to_utf8(ev)
    if List.len(bytes) == 1 {
        match List.first(bytes) {
            Ok(digit) => if digit >= 48 and digit <= 54 digit.to_u64() - 48 else 255
            Err(_) => 255
        }
    } else {
        255
    }
}

## The column an input names: a digit "0".."6", or a pointer click on the
## board. 255 means "not a move".
move_of : Str -> U64
move_of = |ev| {
    digit = parse_column(ev)
    if digit <= 6 digit else click_column(ev)
}

## A primary click anywhere in a column of the rendered board drops a
## piece there. `view` draws board row r as surface row r and board column
## c as surface column c, so a click at (c, r) with c <= 6 and r <= 5 names
## column c. Only the click-classified primary `release` counts: the press
## before it, drags, long presses, other buttons, and clicks off the board
## (the status line included) are not moves.
click_column : Str -> U64
click_column = |ev| match RocJson.decode(ev) {
    Ok(doc) => {
        is_release = string_field(doc, "type") == "pointer" and string_field(doc, "event") == "release"
        is_click = is_release and string_field(doc, "button") == "primary" and bool_field(doc, "is_click")
        x = u64_field(doc, "x")
        y = u64_field(doc, "y")
        if is_click and y <= 5 and x <= 6 x else 255
    }
    Err(_) => 255
}

field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) => found
        Err(_) => RocJson.Null
    }

string_field : RocJson, Str -> Str
string_field = |value, key|
    match RocJson.as_string(field(value, key)) {
        Ok(text) => text
        Err(_) => ""
    }

bool_field : RocJson, Str -> Bool
bool_field = |value, key|
    match RocJson.as_bool(field(value, key)) {
        Ok(b) => b
        Err(_) => Bool.False
    }

## A non-negative integer field; 255 when absent or not a U64.
u64_field : RocJson, Str -> U64
u64_field = |value, key|
    match RocJson.as_number(field(value, key)) {
        Ok(text) =>
            match U64.from_str(text) {
                Ok(n) => n
                Err(_) => 255
            }

        Err(_) => 255
    }

cell_at : List(U8), U64 -> U8
cell_at = |cells, index|
    match List.get(cells, index) {
        Ok(byte) => byte
        Err(_) => empty_cell
    }

mark_name = |cell| if cell == x_mark "X" else "O"

## The board index a piece dropped in `column` lands on: the lowest empty
## row of that column. 255 means the column is full.
drop_index : List(U8), U64 -> U64
drop_index = |cells, column|
    List.fold(
        [5, 4, 3, 2, 1, 0],
        255,
        |found, row| {
            index = row * 7 + column
            if found != 255 {
                found
            } else if cell_at(cells, index) == empty_cell {
                index
            } else {
                255
            }
        },
    )

## Four equal pieces starting at `index` and stepping by `step`.
line_of_four : List(U8), U64, U64 -> Bool
line_of_four = |cells, index, step| {
    cell = cell_at(cells, index)
    cell != empty_cell
    and cell == cell_at(cells, index + step)
    and cell == cell_at(cells, index + 2 * step)
    and cell == cell_at(cells, index + 3 * step)
}

## The winner whose line of four starts at `index`, reading right, down,
## down-right, or down-left; "" when no line starts there. The bounds keep
## every line inside the board, so a line never wraps to the next row.
winner_at : List(U8), U64 -> Str
winner_at = |cells, index| {
    row = index / 7
    col = index % 7
    right = col <= 3 and line_of_four(cells, index, 1)
    down = row <= 2 and line_of_four(cells, index, 7)
    down_right = row <= 2 and col <= 3 and line_of_four(cells, index, 8)
    down_left = row <= 2 and col >= 3 and line_of_four(cells, index, 6)
    if right or down or down_right or down_left mark_name(cell_at(cells, index)) else ""
}

winner_of : List(U8) -> Str
winner_of = |cells|
    List.fold(
        List.map_with_index(cells, |_cell, index| index),
        "",
        |found, index| if found != "" found else winner_at(cells, index),
    )

## No piece sits over an empty cell: every piece above the bottom row
## rests on another piece.
settled : List(U8) -> Bool
settled = |cells|
    List.all(
        List.map_with_index(cells, |cell, index| { cell: cell, index: index }),
        |entry| entry.cell == empty_cell or entry.index >= 35 or cell_at(cells, entry.index + 7) != empty_cell,
    )

## Six rows of seven cells, each ending in a newline.
rows_text : List(U8) -> Str
rows_text = |cells| {
    bytes = List.fold(
        List.map_with_index(cells, |cell, index| { cell: cell, index: index }),
        [],
        |acc, entry| {
            with_cell = List.append(acc, entry.cell)
            if entry.index % 7 == 6 List.append(with_cell, 10) else with_cell
        },
    )
    bytes_to_str(bytes, "")
}

# --- expects ---------------------------------------------------------------

play : List(Str) -> Model
play = |moves| List.fold(moves, init(0), |m, mv| update(m, 1, mv))

expect init(0).board == empty_board and List.len(Str.to_utf8(empty_board)) == 42

# Pieces fall to the lowest empty row of their column and stack.
expect play(["3"]).board == "--------------------------------------X---"
expect play(["3", "3"]).board == "-------------------------------O------X---"
expect view(play(["3"])) == "-------\n-------\n-------\n-------\n-------\n---X---\nplays=1 next=O"

# Vertical, horizontal and diagonal lines of four win.
vertical : Model
vertical = play(["0", "1", "0", "1", "0", "1", "0"])

expect vertical.winner == "X" and vertical.plays == 7 and vertical.board == "--------------X------XO-----XO-----XO-----"
expect play(["0", "0", "1", "1", "2", "2", "3"]).winner == "X"
expect play(["0", "0", "1", "1", "2", "2", "3"]).board == "----------------------------OOO----XXXX---"

diagonal : Model
diagonal = play(["0", "1", "1", "2", "2", "3", "2", "3", "3", "6", "3"])

expect diagonal.winner == "X" and diagonal.plays == 11 and diagonal.board == "-----------------X-----XX----XXO---XOOO--O"

# Three in a row is not a win, and a line never wraps to the next row.
expect play(["0", "0", "1", "1", "2", "2"]).winner == ""
expect {
    # X holds row 4 columns 4-6 and row 5 column 0: four in a row only if
    # a line wrapped from one row to the next.
    wrapped = play(["0", "4", "4", "5", "5", "6", "6"])
    wrapped.winner == "" and wrapped.plays == 7
}

# Moves after a win, full columns, and anything that is not a column are
# ignored; reset starts over.
expect update(vertical, 1, "5") == vertical
expect {
    full = play(["0", "0", "0", "0", "0", "0"])
    full.board == "O------X------O------X------O------X------" and update(full, 1, "0") == full
}
expect update(init(0), 1, "7") == init(0)
expect update(init(0), 1, "x") == init(0)
expect update(init(0), 1, "{not json") == init(0)
expect update(vertical, 1, "reset") == init(0)
expect update(vertical, 1, "  reset\n") == init(0)

# Snapshots round-trip, and boards play could not reach restore a new game.
expect restore(snapshot(diagonal)) == diagonal
expect restore(snapshot(play(["3", "3"]))).plays == 2
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect restore("X-----------------------------------------") == init(0)
expect restore("-----------------------------------------O") == init(0)

expect Str.contains(records(vertical), "\"result_kind\":\"match\"")
expect Str.contains(records(vertical), "\"outcome\":\"X\"")
expect Str.contains(records(play(["3"])), "\"outcome\":\"in_progress\"")

## Pointer clicks: a click release anywhere in a column plays it; the press
## before it, slow releases and clicks off the board leave the game alone.
click_release = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
press_at = "{\"environment\":\"android\",\"event\":\"press\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":3,\"y\":0}"
slow_release = "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":300,\"is_click\":false,\"pointer_id\":0,\"type\":\"pointer\",\"x\":3,\"y\":0}"

expect update(init(0), 1, click_release("3", "0")) == play(["3"])
expect update(init(0), 1, click_release("3", "5")) == play(["3"])
expect update(init(0), 1, press_at) == init(0)
expect update(init(0), 1, slow_release) == init(0)
expect update(init(0), 1, click_release("3", "6")) == init(0)
expect update(init(0), 1, click_release("7", "0")) == init(0)

# Resume from a checkpoint and mix keyboard and pointer moves: the
# finished game matches the one played straight through.
expect {
    checkpoint = play(["0", "1", "1", "2", "2"])
    restored = restore(snapshot(checkpoint))
    finished = List.fold(
        [click_release("3", "0"), "2", "3", "3", "6", click_release("3", "2")],
        restored,
        |m, mv| update(m, 1, mv),
    )
    restored == checkpoint and finished == diagonal and records(finished) == records(diagonal)
}
