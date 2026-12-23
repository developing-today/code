import lib.RocJson

# Hnefatafl's initial rules slice: deterministic 11x11 setup and legal rook
# movement. Captures and terminal rules are added in follow-up slices.

board_size : U64
board_size = 11

board_cells : U64
board_cells = board_size * board_size

empty_cell : U8
empty_cell = 46

attacker_cell : U8
attacker_cell = 65

defender_cell : U8
defender_cell = 68

king_cell : U8
king_cell = 75

Model : {
    board : Str,
    seed : U64,
    turn : Str,
    phase : Str,
    winner : Str,
    plies : U64,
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

opening_rows : List(Str)
opening_rows = [
    "...AAAAA...",
    ".....A.....",
    "...........",
    "A....D....A",
    "A...DDD...A",
    "AA.DDKDD.AA",
    "A...DDD...A",
    "A....D....A",
    "...........",
    ".....A.....",
    "...AAAAA...",
]

opening_board : Str
opening_board = List.fold(opening_rows, "", |board, row| Str.concat(board, row))

init : U64 -> Model
init = |seed| {
    board: opening_board,
    seed,
    turn: "attackers",
    phase: "playing",
    winner: "",
    plies: 0,
}

update : Model, U64, Str -> Model
update = |model, _pid, event|
    if model.phase != "playing" {
        model
    } else {
        match RocJson.decode(event) {
            Err(_) => model
            Ok(command) =>
                if string_field(command, "kind") != "move" {
                    model
                } else {
                    move_piece(model, number_field(command, "from"), number_field(command, "to"))
                }
        }
    }

move_piece : Model, U64, U64 -> Model
move_piece = |model, from, to|
    if legal_move(model, from, to) {
        piece = cell_at(model.board, from)
        board = set_cell(set_cell(model.board, from, empty_cell), to, piece)
        escaped = is_king(piece) and is_corner(to)
        {
            ..model,
            board,
            turn: other_turn(model.turn),
            phase: if escaped { "finished" } else { "playing" },
            winner: if escaped { "defenders" } else { "" },
            plies: model.plies + 1,
        }
    } else {
        model
    }

legal_move : Model, U64, U64 -> Bool
legal_move = |model, from, to| {
    if from >= board_cells or to >= board_cells or from == to {
        Bool.False
    } else {
        piece = cell_at(model.board, from)
        if !belongs_to_turn(piece, model.turn) or cell_at(model.board, to) != empty_cell {
            Bool.False
        } else if !is_king(piece) and (is_corner(to) or to == throne_index) {
            Bool.False
        } else {
            path_is_clear(model.board, from, to)
        }
    }
}

throne_index : U64
throne_index = 5 * board_size + 5

belongs_to_turn : U8, Str -> Bool
belongs_to_turn = |piece, turn|
    if turn == "attackers" {
        piece == attacker_cell
    } else {
        piece == defender_cell or piece == king_cell
    }

is_king : U8 -> Bool
is_king = |piece| piece == king_cell

is_corner : U64 -> Bool
is_corner = |index|
    index == 0 or index == board_size - 1 or
    index == board_cells - board_size or index == board_cells - 1

other_turn : Str -> Str
other_turn = |turn| if turn == "attackers" "defenders" else "attackers"

path_is_clear : Str, U64, U64 -> Bool
path_is_clear = |board, from, to|
    if from / board_size == to / board_size {
        if from < to {
            clear_horizontal(board, from + 1, to, Bool.True)
        } else {
            clear_horizontal(board, from - 1, to, Bool.False)
        }
    } else if from % board_size == to % board_size {
        if from < to {
            clear_vertical(board, from + board_size, to, Bool.True)
        } else {
            clear_vertical(board, from - board_size, to, Bool.False)
        }
    } else {
        Bool.False
    }

clear_horizontal : Str, U64, U64, Bool -> Bool
clear_horizontal = |board, at, to, forward|
    if at == to {
        Bool.True
    } else if cell_at(board, at) != empty_cell {
        Bool.False
    } else if forward {
        clear_horizontal(board, at + 1, to, forward)
    } else {
        clear_horizontal(board, at - 1, to, forward)
    }

clear_vertical : Str, U64, U64, Bool -> Bool
clear_vertical = |board, at, to, forward|
    if at == to {
        Bool.True
    } else if cell_at(board, at) != empty_cell {
        Bool.False
    } else if forward {
        clear_vertical(board, at + board_size, to, forward)
    } else {
        clear_vertical(board, at - board_size, to, forward)
    }

cell_at : Str, U64 -> U8
cell_at = |board, index|
    match List.get(Str.to_utf8(board), index) {
        Ok(cell) => cell
        Err(_) => empty_cell
    }

set_cell : Str, U64, U8 -> Str
set_cell = |board, index, value| {
    cells = Str.to_utf8(board)
    match List.set(cells, index, value) {
        Ok(updated) => bytes_to_str(updated, board)
        Err(_) => board
    }
}

count_cell : Str, U8 -> U64
count_cell = |board, wanted|
    List.fold(Str.to_utf8(board), 0, |total, cell|
        if cell == wanted { total + 1 } else { total })

find_king : Str -> U64
find_king = |board| find_cell(Str.to_utf8(board), king_cell, 0)

find_cell : List(U8), U8, U64 -> U64
find_cell = |cells, wanted, index|
    if index >= List.len(cells) {
        board_cells
    } else if List.get(cells, index) == Ok(wanted) {
        index
    } else {
        find_cell(cells, wanted, index + 1)
    }

view : Model -> Str
view = |model| {
    rows = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10], |row_index|
        bytes_to_str(List.sublist(Str.to_utf8(model.board), {
            start: row_index * board_size,
            len: board_size,
        }), "..........."))
    "${Str.join_with(rows, "\n")}\nturn=${model.turn} phase=${model.phase}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "board", value: RocJson.String(model.board) },
        { key: "turn", value: RocJson.String(model.turn) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "winner", value: RocJson.String(model.winner) },
        { key: "plies", value: RocJson.Number(model.plies.to_str()) },
    ]),
)

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| encode_or_crash(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "board", value: RocJson.String(model.board) },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "turn", value: RocJson.String(model.turn) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "winner", value: RocJson.String(model.winner) },
        { key: "plies", value: RocJson.Number(model.plies.to_str()) },
    ]),
)

restore : Str -> Model
restore = |text|
    match RocJson.decode(text) {
        Err(_) => init(0)
        Ok(doc) => {
            board = string_field(doc, "board")
            seed = number_field(doc, "seed")
            turn = string_field(doc, "turn")
            phase = string_field(doc, "phase")
            winner = string_field(doc, "winner")
            plies = number_field(doc, "plies")
            playing = phase == "playing" and winner == ""
            defenders_won = phase == "finished" and winner == "defenders" and
                is_corner(find_king(board))
            if valid_board(board) and (turn == "attackers" or turn == "defenders") and
                ((playing and !is_corner(find_king(board))) or defenders_won) {
                { board, seed, turn, phase, winner, plies }
            } else {
                init(0)
            }
        }
    }

valid_board : Str -> Bool
valid_board = |board| {
    cells = Str.to_utf8(board)
    List.len(cells) == board_cells
        and List.all(cells, |cell| cell == empty_cell or cell == attacker_cell or cell == defender_cell or cell == king_cell)
        and count_cell(board, king_cell) == 1
}

field : RocJson, Str -> RocJson
field = |doc, key|
    match RocJson.get(doc, key) {
        Ok(found) => found
        Err(_) => RocJson.Null
    }

string_field : RocJson, Str -> Str
string_field = |doc, key|
    match RocJson.as_string(field(doc, key)) {
        Ok(value) => value
        Err(_) => ""
    }

number_field : RocJson, Str -> U64
number_field = |doc, key|
    match RocJson.as_number(field(doc, key)) {
        Ok(text) =>
            match U64.from_str(text) {
                Ok(value) => value
                Err(_) => 0
            }
        Err(_) => 0
    }

encode_or_crash = |value|
    match RocJson.encode(value) {
        Ok(text) => text
        Err(_) => crash "Hnefatafl attempted to encode invalid JSON"
    }

bytes_to_str : List(U8), Str -> Str
bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) {
    Ok(text) => text
    Err(_) => fallback
}

# Oracles use the explicit 11-row opening as the reference corpus, and the
# transition invariants require one rook path, one piece moved and one turn.
expect opening_board == Str.join_with(opening_rows, "")
expect init(7).board == opening_board and init(99).board == opening_board
expect count_cell(opening_board, attacker_cell) == 24
expect count_cell(opening_board, defender_cell) == 12
expect count_cell(opening_board, king_cell) == 1
expect List.len(Str.to_utf8(opening_board)) == board_cells

opening_move : Model
opening_move = update(init(7), 1, "{\"kind\":\"move\",\"from\":16,\"to\":15}")

expect cell_at(opening_move.board, 16) == empty_cell
expect cell_at(opening_move.board, 15) == attacker_cell
expect opening_move.turn == "defenders" and opening_move.plies == 1
expect update(opening_move, 1, "{\"kind\":\"move\",\"from\":15,\"to\":14}") == opening_move
expect update(init(7), 1, "{\"kind\":\"move\",\"from\":16,\"to\":26}") == init(7)
expect update(init(7), 1, "{\"kind\":\"move\",\"from\":3,\"to\":7}") == init(7)
expect restore(snapshot(opening_move)) == opening_move
expect restore("not-json") == init(0)

king_at_edge : Model
king_at_edge = {
    ..init(11),
    board: set_cell(set_cell(init(11).board, throne_index, empty_cell), 1, king_cell),
    turn: "defenders",
}

king_escapes = update(king_at_edge, 1, "{\"kind\":\"move\",\"from\":1,\"to\":0}")
expect king_escapes.phase == "finished" and king_escapes.winner == "defenders"
expect restore(snapshot(king_escapes)) == king_escapes

defender_at_edge : Model
defender_at_edge = {
    ..init(0),
    board: set_cell(set_cell(set_cell(init(0).board, throne_index, empty_cell), 2, king_cell), 1, defender_cell),
    turn: "defenders",
}

defender_at_throne : Model
defender_at_throne = {
    ..init(0),
    board: set_cell(set_cell(init(0).board, throne_index, empty_cell), throne_index - 1, king_cell),
    turn: "defenders",
}

expect update(defender_at_edge, 1, "{\"kind\":\"move\",\"from\":1,\"to\":0}") == defender_at_edge
expect update(defender_at_throne, 1, "{\"kind\":\"move\",\"from\":61,\"to\":60}") == defender_at_throne
