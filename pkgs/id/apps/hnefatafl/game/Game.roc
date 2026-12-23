import lib.RocJson

# Hnefatafl on the 11x11 Fetlar board. The attackers (A) move first; every
# piece moves like a rook and only the king (K) may stop on the throne or a
# corner. A piece moved so that an enemy soldier sits between it and another
# of its own side, a corner or the empty throne captures that soldier; moving
# between two enemies is safe. The king is captured when attackers close all
# four sides, or three sides and the empty throne, and cannot be captured on
# the board's edge. The defenders (D) win when the king reaches a corner; the
# attackers win by capturing him; a side left with no legal move loses.
#
# Moves are typed as two squares, files a to k and ranks 1 to 11 from the
# bottom ("f10 e10" or "f10-e10"), or sent as {"kind":"move","from":i,"to":j}
# with row-major indices.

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


update = |model, _pid, event|
    if event == "reset" {
        init(model.seed)
    } else if model.phase != "playing" {
        model
    } else {
        typed = parse_move(event)
        if typed.ok {
            move_piece(model, typed.from, typed.to)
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
    }

move_piece : Model, U64, U64 -> Model
move_piece = |model, from, to|
    if legal_move(model, from, to) {
        piece = cell_at(model.board, from)
        moved = set_cell(set_cell(model.board, from, empty_cell), to, piece)
        board = capture_around(moved, to, model.turn)
        next = other_turn(model.turn)
        winner =
            if is_king(piece) and is_corner(to) {
                "defenders"
            } else if model.turn == "attackers" and king_captured(board) {
                "attackers"
            } else if !has_any_move(board, next) {
                model.turn
            } else {
                ""
            }
        {
            ..model,
            board,
            turn: next,
            phase: if winner == "" { "playing" } else { "finished" },
            winner,
            plies: model.plies + 1,
        }
    } else {
        model
    }

## ---- typed moves --------------------------------------------------------------

Typed : { ok : Bool, from : U64, to : U64 }

Square : { ok : Bool, index : U64, rest : List(U8) }

no_square : Square
no_square = { ok: Bool.False, index: 0, rest: [] }

is_digit : U8 -> Bool
is_digit = |b| b >= 48 and b <= 57

## A square such as "a1" (bottom left) or "k11" (top right), with what follows.
parse_square : List(U8) -> Square
parse_square = |bytes| {
    letter = List.get(bytes, 0) ?? 0
    d1 = List.get(bytes, 1) ?? 0
    d2 = List.get(bytes, 2) ?? 0
    if letter < 97 or letter > 107 or !is_digit(d1) {
        no_square
    } else {
        two = is_digit(d2)
        rank = if two { (U8.to_u64(d1) - 48) * 10 + U8.to_u64(d2) - 48 } else { U8.to_u64(d1) - 48 }
        if rank < 1 or rank > board_size {
            no_square
        } else {
            col = U8.to_u64(letter) - 97
            row = board_size - rank
            { ok: Bool.True, index: row * board_size + col, rest: List.drop_first(bytes, if two { 3 } else { 2 }) }
        }
    }
}

parse_move : Str -> Typed
parse_move = |text| {
    bytes = List.keep_if(
        List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 75 { b + 32 } else { b }),
        |b| b != 32 and b != 45,
    )
    first = parse_square(bytes)
    second = parse_square(first.rest)
    if first.ok and second.ok and List.len(second.rest) == 0 {
        { ok: Bool.True, from: first.index, to: second.index }
    } else {
        { ok: Bool.False, from: 0, to: 0 }
    }
}

square_name : U64 -> Str
square_name = |index| {
    files = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k"]
    rank = board_size - index // board_size
    "${List.get(files, index % board_size) ?? "?"}${rank.to_str()}"
}

## ---- captures and the end of the game ----------------------------------------

Step : { ok : Bool, index : U64 }

## The cell dr rows and dc columns away, if it is on the board.
step_from : U64, I64, I64 -> Step
step_from = |index, dr, dc| {
    r = U64.to_i64_wrap(index // board_size) + dr
    c = U64.to_i64_wrap(index % board_size) + dc
    size = U64.to_i64_wrap(board_size)
    if r < 0 or c < 0 or r >= size or c >= size {
        { ok: Bool.False, index: 0 }
    } else {
        { ok: Bool.True, index: I64.to_u64_wrap(r * size + c) }
    }
}

directions : List({ dr : I64, dc : I64 })
directions = [{ dr: -1, dc: 0 }, { dr: 1, dc: 0 }, { dr: 0, dc: -1 }, { dr: 0, dc: 1 }]

## Whether a square closes a capture for the side that just moved.
hostile_for : Str, U64, Str -> Bool
hostile_for = |board, index, side| {
    cell = cell_at(board, index)
    belongs_to_turn(cell, side) or is_corner(index) or (index == throne_index and cell == empty_cell)
}

## A soldier of the other side that a custodial capture can take; the king is never taken this way.
capturable_by : U8, Str -> Bool
capturable_by = |cell, side| if side == "attackers" { cell == defender_cell } else { cell == attacker_cell }

capture_around : Str, U64, Str -> Str
capture_around = |board, to, side|
    List.fold(directions, board, |b, d| {
        near = step_from(to, d.dr, d.dc)
        far = step_from(to, d.dr * 2, d.dc * 2)
        if near.ok and far.ok and capturable_by(cell_at(b, near.index), side) and hostile_for(b, far.index, side) {
            set_cell(b, near.index, empty_cell)
        } else {
            b
        }
    })

on_edge : U64 -> Bool
on_edge = |index| {
    r = index // board_size
    c = index % board_size
    r == 0 or c == 0 or r == board_size - 1 or c == board_size - 1
}

king_captured : Str -> Bool
king_captured = |board| {
    king = find_king(board)
    if king >= board_cells or on_edge(king) {
        Bool.False
    } else {
        List.all(directions, |d| {
            n = step_from(king, d.dr, d.dc)
            cell = cell_at(board, n.index)
            n.ok and (cell == attacker_cell or (n.index == throne_index and cell == empty_cell))
        })
    }
}

## Whether a piece can stop somewhere along a ray: an empty square that is
## not the throne or a corner, unless the piece is the king.
ray_has_stop : Str, U64, { dr : I64, dc : I64 }, I64, Bool -> Bool
ray_has_stop = |board, from, d, distance, king|
    if distance > U64.to_i64_wrap(board_size) {
        Bool.False
    } else {
        at = step_from(from, d.dr * distance, d.dc * distance)
        if !at.ok or cell_at(board, at.index) != empty_cell {
            Bool.False
        } else if king or !(is_corner(at.index) or at.index == throne_index) {
            Bool.True
        } else {
            ray_has_stop(board, from, d, distance + 1, king)
        }
    }

has_any_move : Str, Str -> Bool
has_any_move = |board, side|
    List.any(List.map_with_index(Str.to_utf8(board), |cell, i| { cell, i }), |sq|
        belongs_to_turn(sq.cell, side) and List.any(directions, |d| ray_has_stop(board, sq.i, d, 1, is_king(sq.cell))))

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
    rows = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10], |row_index| {
        rank = board_size - row_index
        label = if rank < 10 { " ${rank.to_str()}" } else { rank.to_str() }
        cells = bytes_to_str(List.sublist(Str.to_utf8(model.board), {
            start: row_index * board_size,
            len: board_size,
        }), "...........")
        "${label} ${cells}"
    })
    status =
        if model.phase == "finished" {
            if model.winner == "defenders" { "The king escaped: the defenders win." } else { "The attackers win." }
        } else {
            "${model.turn} to move, for example f10 e10"
        }
    "${Str.join_with(rows, "\n")}\n   abcdefghijk\nturn=${model.turn} phase=${model.phase}\n${status}"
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
        { key: "attackers", value: RocJson.Number(count_cell(model.board, attacker_cell).to_str()) },
        { key: "defenders", value: RocJson.Number(count_cell(model.board, defender_cell).to_str()) },
        { key: "king", value: RocJson.String(square_name(find_king(model.board))) },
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
            escaped = is_corner(find_king(board))
            finished = phase == "finished" and (
                (winner == "defenders" and (escaped or !has_any_move(board, "attackers")))
                or (winner == "attackers" and !escaped and (king_captured(board) or !has_any_move(board, "defenders")))
            )
            if valid_board(board) and (turn == "attackers" or turn == "defenders") and
                ((playing and !escaped) or finished) {
                { board, seed, turn, phase, winner, plies }
            } else {
                init(0)
            }
        }
    }

valid_board : Str -> Bool
valid_board = |board| {
    cells = Str.to_utf8(board)
    List.len(cells) == board_cells and
    List.all(cells, |cell|
        cell == empty_cell or cell == attacker_cell or cell == defender_cell or cell == king_cell) and
    count_cell(board, king_cell) == 1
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

## ---- captures, endings and typed moves ----------------------------------------

empty_board : Str
empty_board = Str.join_with(List.repeat("...........", 11), "")

## A position built on an empty board, with the given side to move.
place : List({ at : U64, piece : U8 }), Str -> Model
place = |pieces, turn| {
    ..init(0),
    board: List.fold(pieces, empty_board, |b, p| set_cell(b, p.at, p.piece)),
    turn,
}

mv : Model, Str -> Model
mv = |model, text| update(model, 1, text)

# Typed squares name the same moves as the JSON events.
expect mv(init(7), "f10 e10") == opening_move and mv(init(7), "F10-E10") == opening_move and mv(init(7), "f10e10") == opening_move
expect parse_move("a1 k11") == { ok: Bool.True, from: 110, to: 10 } and !parse_move("l1 a1").ok and !parse_move("a0 a1").ok and !parse_move("a12 a1").ok
expect !parse_move("f10 e10 x").ok and !parse_move("").ok and square_name(16) == "f10" and square_name(110) == "a1"
expect mv(opening_move, "reset") == init(7) and mv(init(7), "f10 f9 f8") == init(7)

# An attacker closes a defender against another attacker.
expect {
    pos = place([{ at: 23, piece: king_cell }, { at: 35, piece: defender_cell }, { at: 34, piece: attacker_cell }, { at: 47, piece: attacker_cell }], "attackers")
    after = move_piece(pos, 47, 36)
    cell_at(after.board, 35) == empty_cell and cell_at(after.board, 36) == attacker_cell and after.phase == "playing" and after.turn == "defenders"
}

# Corners and the empty throne are hostile to the soldier between.
expect {
    corner = move_piece(place([{ at: 60, piece: king_cell }, { at: 1, piece: defender_cell }, { at: 13, piece: attacker_cell }], "attackers"), 13, 2)
    throne = move_piece(place([{ at: 100, piece: king_cell }, { at: 59, piece: defender_cell }, { at: 47, piece: attacker_cell }], "attackers"), 47, 58)
    cell_at(corner.board, 1) == empty_cell and cell_at(throne.board, 59) == empty_cell
}

# Moving between two enemies is safe; the king helps the defenders capture.
expect {
    safe = move_piece(place([{ at: 100, piece: king_cell }, { at: 34, piece: attacker_cell }, { at: 36, piece: attacker_cell }, { at: 24, piece: defender_cell }], "defenders"), 24, 35)
    partner = move_piece(place([{ at: 34, piece: king_cell }, { at: 35, piece: attacker_cell }, { at: 47, piece: defender_cell }, { at: 99, piece: attacker_cell }], "defenders"), 47, 36)
    cell_at(safe.board, 35) == defender_cell and count_cell(safe.board, attacker_cell) == 2
    and cell_at(partner.board, 35) == empty_cell and partner.phase == "playing"
}

# Four attackers, or three and the empty throne, capture the king.
expect {
    open = move_piece(place([{ at: 38, piece: king_cell }, { at: 27, piece: attacker_cell }, { at: 37, piece: attacker_cell }, { at: 39, piece: attacker_cell }, { at: 52, piece: attacker_cell }], "attackers"), 52, 49)
    beside = move_piece(place([{ at: 49, piece: king_cell }, { at: 38, piece: attacker_cell }, { at: 48, piece: attacker_cell }, { at: 72, piece: attacker_cell }], "attackers"), 72, 50)
    open.phase == "finished" and open.winner == "attackers" and beside.winner == "attackers"
    and restore(snapshot(open)) == open and restore(snapshot(beside)) == beside
    and Str.contains(view(open), "The attackers win.") and mv(open, "a4 a5") == open
}

# The king cannot be captured on the edge, but a side with no move loses.
expect {
    pieces = [{ at: 5, piece: king_cell }, { at: 4, piece: attacker_cell }, { at: 6, piece: attacker_cell }, { at: 19, piece: attacker_cell }]
    guarded = move_piece(place(List.append(pieces, { at: 100, piece: defender_cell }), "attackers"), 19, 16)
    stuck = move_piece(place(pieces, "attackers"), 19, 16)
    guarded.phase == "playing" and stuck.phase == "finished" and stuck.winner == "attackers" and restore(snapshot(stuck)) == stuck
}

# A forged finish does not restore; the opening view has coordinates.
expect {
    forged = { ..init(3), phase: "finished", winner: "attackers" }
    restore(snapshot(forged)) == init(0)
    and Str.contains(view(init(0)), "10 .....A.....") and Str.contains(view(init(0)), "   abcdefghijk")
    and Str.contains(records(init(0)), "\"attackers\":24") and Str.contains(records(init(0)), "\"king\":\"f6\"")
}
expect has_any_move(opening_board, "attackers") and has_any_move(opening_board, "defenders")
