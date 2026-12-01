import lib.RocJson

# A two-player tic-tac-toe game.
#
# State is a 9-character board string, the ply count, and the winner. The
# turn is the ply parity, so `update` is a pure function of (model, event)
# and any host replays it identically. Players send the cell they want
# (a digit 0-8 as a string) or "reset"; occupied cells, moves after a win,
# and moves outside the board are ignored.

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
        cell = parse_cell(trimmed)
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
