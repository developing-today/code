import lib.RocJson

# A two-player tic-tac-toe game.
#
# State is a 9-character board string, the ply count, and the winner. The
# turn is the ply parity, so `update` is a pure function of (model, event)
# and any host replays it identically. Players send the cell they want
# (a digit 0-8 as a string), click it (a pointer click on the rendered
# board, #18751), or send "reset"; occupied cells, moves after a win, and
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

init : U64 -> Model
init = |_seed| { board: "---------", plays: 0, winner: "" }

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    trimmed = trim_ascii(ev)
    if trimmed == "reset" or trimmed == "RESET" {
        init(0)
    } else {
        cell = move_of(trimmed)
        if model.winner != "" or cell > 8 {
            model
        } else {
            cells = Str.to_utf8(model.board)
            if cell_at(cells, cell) != empty_cell {
                model
            } else {
                mark = if model.plays % 2 == 0 x_mark else o_mark
                match List.set(cells, cell, mark) {
                    Ok(updated) => {
                        next_winner = winner_of(updated)
                        next_board = bytes_to_str(updated, "---------")
                        { board: next_board, plays: model.plays + 1, winner: next_winner }
                    }
                    Err(_) => model
                }
            }
        }
    }
}

view : Model -> Str
view = |model| {
    state = if model.winner != "" {
        "winner=${model.winner}"
    } else if model.plays >= 9 {
        "draw"
    } else {
        turn = if model.plays % 2 == 0 "X" else "O"
        "next=${turn}"
    }
    "${model.board}  plays=${model.plays.to_str()} ${state}"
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
    } else if model.plays >= 9 {
        "draw"
    } else {
        "in_progress"
    }

result_summary : Model -> Str
result_summary = |model|
    if model.winner != "" {
        "${model.winner} wins in ${model.plays.to_str()} plays"
    } else if model.plays >= 9 {
        "Draw after 9 plays"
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
                { key: "app_id", value: RocJson.String("tic-tac-toe") },
                { key: "result_kind", value: RocJson.String("match") },
                { key: "players", value: RocJson.Array([RocJson.String("X"), RocJson.String("O")]) },
                { key: "outcome", value: RocJson.String(result_outcome(model)) },
                { key: "summary", value: RocJson.String(result_summary(model)) },
            ]),
        },
    ]),
)

## The board is the whole state: the ply count is the number of marks on it
## and the winner follows from its lines, so nothing else is stored.
snapshot : Model -> Str
snapshot = |model| model.board

restore : Str -> Model
restore = |board| {
    cells = Str.to_utf8(board)
    valid = List.len(cells) == 9 and List.all(cells, |c| c == empty_cell or c == x_mark or c == o_mark)
    if !valid {
        init(0)
    } else {
        marks = List.keep_if(cells, |cell| cell != empty_cell)
        win = winner_of(cells)
        restored_board = bytes_to_str(cells, "---------")
        { board: restored_board, plays: List.len(marks), winner: win }
    }
}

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
        is_release = string_field(doc, "type") == "pointer" and string_field(doc, "event") == "release"
        is_click = is_release and string_field(doc, "button") == "primary" and bool_field(doc, "is_click")
        x = u64_field(doc, "x")
        y = u64_field(doc, "y")
        if is_click and y == 0 and x <= 8 x else 255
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

# --- expects ---------------------------------------------------------------

expect init(0).board == "---------"
expect update(init(0), 1, "0").board == "X--------"
expect restore(snapshot(update(init(0), 1, "4"))).plays == 1

win_seq : Model
win_seq = List.fold(["0", "3", "1", "4", "2"], init(0), |m, mv| update(m, 1, mv))

expect win_seq.winner == "X" and win_seq.plays == 5 and win_seq.board == "XXXOO----"
expect update(win_seq, 1, "5").plays == 5
expect update(win_seq, 1, "reset") == init(0)
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect Str.contains(records(win_seq), "\"result_kind\":\"match\"")
expect Str.contains(records(win_seq), "\"outcome\":\"X\"")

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
expect {
    first = update(init(0), 11, "0")
    checkpoint = update(first, 22, click_release("3", "0"))
    restored = restore(snapshot(checkpoint))
    rejected = update(restored, 11, click_release("3", "0"))
    third = update(rejected, 11, "1")
    fourth = update(third, 22, "4")
    finished = update(fourth, 11, click_release("2", "0"))
    view(restored) == "X--O-----  plays=2 next=X"
    and rejected == restored
    and finished.board == "XXXOO----"
    and finished.plays == 5
    and records(finished) == records(win_seq)
}
