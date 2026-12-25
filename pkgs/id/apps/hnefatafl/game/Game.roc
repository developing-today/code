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
# with row-major indices. Two players share the board by default; "cpu"
# hands the defenders to a deterministic greedy CPU ("cpu attackers" hands
# it the attackers, who move first; "cpu off" returns to hotseat), "undo"
# takes back the last ply (the last round against the CPU), "next" starts
# a rematch with the CPU side swapped once the game is finished, and
# "reset" / "help" do what they say. The view footer carries the same
# commands as buttons: [CPU] [Undo] [Next] [Reset].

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
    # Side the CPU plays: "", "attackers" or "defenders".
    cpu : Str,
    # Boards before each ply, concatenated (121 cells each), oldest first.
    history : Str,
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
    cpu: "",
    history: "",
    notice: "",
}

help_text : Str
help_text = "commands: cpu (CPU plays defenders), cpu attackers, cpu off, undo, next (rematch after the game), reset, help; move like f10 e10"

update : Model, U64, Str -> Model
update = |model, _pid, event|
    if event == "reset" or event == "Reset" or event == "[Reset]" {
        reset_model(model)
    } else if event == "cpu" or event == "CPU" or event == "[CPU]" {
        set_cpu(model, if model.cpu == "defenders" { "" } else { "defenders" })
    } else if event == "cpu attackers" {
        set_cpu(model, "attackers")
    } else if event == "cpu defenders" {
        set_cpu(model, "defenders")
    } else if event == "cpu off" {
        set_cpu(model, "")
    } else if event == "undo" or event == "Undo" or event == "[Undo]" {
        undo_model(model)
    } else if event == "next" or event == "Next" or event == "[Next]" {
        next_model(model)
    } else if event == "help" {
        { ..model, notice: help_text }
    } else if model.phase != "playing" {
        model
    } else if model.cpu != "" and model.turn == model.cpu {
        # A restored snapshot can leave the CPU to move; it moves now.
        cpu_turn(model)
    } else {
        moved = attempt_move(model, event)
        if moved.plies == model.plies {
            model
        } else {
            cpu_turn({ ..moved, notice: "" })
        }
    }

attempt_move : Model, Str -> Model
attempt_move = |model, event| {
    typed = parse_move(event)
    if typed.ok {
        move_piece(model, typed.from, typed.to)
    } else {
        match RocJson.decode(event) {
            Err(_) => model
            Ok(command) =>
                if RocJson.get_string_or(command, "kind", "") != "move" {
                    model
                } else {
                    move_piece(model, number_field(command, "from"), number_field(command, "to"))
                }
        }
    }
}

## A fresh board keeping the CPU side; the CPU moves at once if it attacks.
reset_model : Model -> Model
reset_model = |model| cpu_turn({ ..init(model.seed), cpu: model.cpu })

## Hand a side to the CPU (or "" for hotseat); it moves at once if the
## side it now plays is to move, so "cpu attackers" opens the game.
set_cpu : Model, Str -> Model
set_cpu = |model, cpu| cpu_turn({
    ..model,
    cpu,
    notice: if cpu == "" { "CPU off: two players, hotseat." } else { "CPU plays ${cpu}." },
})

## Take back the last ply, or the last round (both plies) against the CPU,
## landing back on the human's turn; a finished game reopens.
undo_model : Model -> Model
undo_model = |model| {
    boards = List.len(Str.to_utf8(model.history)) // board_cells
    steps = if model.cpu == "" or model.turn == model.cpu { 1 } else { 2 }
    if boards < steps {
        { ..model, notice: "Nothing to undo." }
    } else {
        bytes = Str.to_utf8(model.history)
        keep = List.len(bytes) - steps * board_cells
        {
            ..model,
            board: bytes_to_str(List.sublist(bytes, { start: keep, len: board_cells }), model.board),
            history: bytes_to_str(List.sublist(bytes, { start: 0, len: keep }), ""),
            turn: if steps == 1 { other_turn(model.turn) } else { model.turn },
            phase: "playing",
            winner: "",
            plies: if model.plies >= steps { model.plies - steps } else { 0 },
            notice: "Undone.",
        }
    }
}

## After the game, a rematch with the CPU side swapped (a fresh board in
## hotseat); before the finish, just a notice.
next_model : Model -> Model
next_model = |model|
    if model.phase != "finished" {
        { ..model, notice: "Finish this game first: next starts a rematch after the final move." }
    } else {
        cpu =
            if model.cpu == "attackers" {
                "defenders"
            } else if model.cpu == "defenders" {
                "attackers"
            } else {
                ""
            }
        cpu_turn({
            ..init(model.seed),
            cpu,
            notice: if cpu == "" { "Rematch: fresh board, hotseat." } else { "Rematch: CPU plays ${cpu}." },
        })
    }

move_piece : Model, U64, U64 -> Model
move_piece = |model, from, to|
    if legal_move(model, from, to) {
        apply_move({ ..model, history: Str.concat(model.history, model.board) }, from, to)
    } else {
        model
    }

## The move itself, without recording history (the CPU scores candidates
## through this, then plays the winner through move_piece).
apply_move : Model, U64, U64 -> Model
apply_move = |model, from, to|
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
legal_move = |model, from, to| legal_on(model.board, model.turn, from, to)

legal_on : Str, Str, U64, U64 -> Bool
legal_on = |board, turn, from, to| {
    if from >= board_cells or to >= board_cells or from == to {
        Bool.False
    } else {
        piece = cell_at(board, from)
        if !belongs_to_turn(piece, turn) or cell_at(board, to) != empty_cell {
            Bool.False
        } else if !is_king(piece) and (is_corner(to) or to == throne_index) {
            Bool.False
        } else {
            path_is_clear(board, from, to)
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

## ---- score, the CPU and danger ---------------------------------------------

all_indices : Str -> List(U64)
all_indices = |board| List.map_with_index(Str.to_utf8(board), |_cell, i| i)

diff_u64 : U64, U64 -> U64
diff_u64 = |a, b| if a >= b { a - b } else { b - a }

manhattan : U64, U64 -> U64
manhattan = |a, b|
    diff_u64(a // board_size, b // board_size) + diff_u64(a % board_size, b % board_size)

## How far the king has come from the throne toward his nearest corner:
## 0 on the throne, 10 in a corner.
king_progress : Str -> U64
king_progress = |board| {
    king = find_king(board)
    if king >= board_cells {
        0
    } else {
        nearest = List.fold([0, board_size - 1, board_cells - board_size, board_cells - 1], board_size * 2, |best, corner|
            if manhattan(king, corner) < best { manhattan(king, corner) } else { best })
        if nearest >= 10 { 0 } else { 10 - nearest }
    }
}

king_mobility : Str -> U64
king_mobility = |board| {
    king = find_king(board)
    List.fold(all_indices(board), 0, |total, to|
        if legal_on(board, "defenders", king, to) { total + 1 } else { total })
}

## Attackers standing on the king's four sides.
adjacent_attackers : Str -> U64
adjacent_attackers = |board| {
    king = find_king(board)
    List.fold(directions, 0, |total, d| {
        n = step_from(king, d.dr, d.dc)
        if n.ok and cell_at(board, n.index) == attacker_cell { total + 1 } else { total }
    })
}

## Attackers closing in: three points beside the king, one a step beyond.
attacker_pressure : Str -> U64
attacker_pressure = |board| {
    king = find_king(board)
    List.fold(List.map_with_index(Str.to_utf8(board), |cell, i| { cell, i }), 0, |total, sq|
        if sq.cell != attacker_cell {
            total
        } else if manhattan(sq.i, king) == 1 {
            total + 3
        } else if manhattan(sq.i, king) == 2 {
            total + 1
        } else {
            total
        })
}

## The live score, from the defenders' side: material (a defender counts
## double an attacker, so the opening scores 0), king progress and king
## mobility, and a decisive swing once the game is finished.
score : Model -> I64
score = |model| {
    material = U64.to_i64_wrap(count_cell(model.board, defender_cell)) * 12 -
        U64.to_i64_wrap(count_cell(model.board, attacker_cell)) * 6
    king = U64.to_i64_wrap(king_progress(model.board)) * 8 +
        U64.to_i64_wrap(king_mobility(model.board)) * 2
    ending =
        if model.phase != "finished" {
            0
        } else if model.winner == "defenders" {
            1000
        } else {
            -1000
        }
    material + king + ending
}

## Greedy one-ply value of a candidate for the side that just moved:
## captures first, then the live score, then the side's own pressure —
## attackers crowd and surround the king, defenders run him to a corner
## while keeping him mobile and clear of attackers.
evaluate_candidate : Model, Model -> I64
evaluate_candidate = |before, after| {
    enemy = if before.turn == "attackers" { defender_cell } else { attacker_cell }
    captures = U64.to_i64_wrap(count_cell(before.board, enemy) - count_cell(after.board, enemy)) * 100
    if before.turn == "attackers" {
        captures - score(after) +
        U64.to_i64_wrap(adjacent_attackers(after.board)) * 35 +
        U64.to_i64_wrap(attacker_pressure(after.board)) * 6
    } else {
        captures + score(after) +
        U64.to_i64_wrap(king_progress(after.board)) * 20 +
        U64.to_i64_wrap(king_mobility(after.board)) * 8 -
        U64.to_i64_wrap(adjacent_attackers(after.board)) * 30
    }
}

CpuChoice : { ok : Bool, from : U64, to : U64, value : I64 }

## Every legal move for the side to move, best greedy value first; ties go
## to the earliest move in board order, so the CPU is deterministic.
choose_cpu_move : Model -> CpuChoice
choose_cpu_move = |model|
    List.fold(all_indices(model.board), { ok: Bool.False, from: 0, to: 0, value: -1000000 }, |best, from|
        if !belongs_to_turn(cell_at(model.board, from), model.turn) {
            best
        } else {
            List.fold(all_indices(model.board), best, |inner, to|
                if legal_on(model.board, model.turn, from, to) {
                    value = evaluate_candidate(model, apply_move(model, from, to))
                    if !inner.ok or value > inner.value {
                        { ok: Bool.True, from, to, value }
                    } else {
                        inner
                    }
                } else {
                    inner
                })
        })

## The CPU completes its turn inside update: one legal move, then play
## returns to the human (or the game is finished).
cpu_turn : Model -> Model
cpu_turn = |model|
    if model.phase != "playing" or model.cpu == "" or model.turn != model.cpu {
        model
    } else {
        choice = choose_cpu_move(model)
        if choice.ok {
            move_piece(model, choice.from, choice.to)
        } else {
            model
        }
    }

## Sides of the king closed by an attacker or the empty throne.
hostile_sides : Str -> U64
hostile_sides = |board| {
    king = find_king(board)
    List.fold(directions, 0, |total, d| {
        n = step_from(king, d.dr, d.dc)
        cell = cell_at(board, n.index)
        if n.ok and (cell == attacker_cell or (n.index == throne_index and cell == empty_cell)) {
            total + 1
        } else {
            total
        }
    })
}

danger_text : Model -> Str
danger_text = |model|
    if model.phase != "playing" {
        ""
    } else {
        king = find_king(model.board)
        near_corner = List.any([0, board_size - 1, board_cells - board_size, board_cells - 1], |corner|
            legal_on(model.board, "defenders", king, corner))
        surrounded = hostile_sides(model.board) == 3
        if near_corner and surrounded {
            "Danger: the king is one move from a corner and surrounded on three sides!"
        } else if near_corner {
            "Danger: the king is one move from a corner!"
        } else if surrounded {
            "Danger: the king is surrounded on three sides!"
        } else {
            ""
        }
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
        } else if model.cpu != "" and model.turn == model.cpu {
            "CPU (${model.cpu}) to move"
        } else if model.cpu != "" {
            "your move (${model.turn}), CPU plays ${model.cpu}; move like f10 e10"
        } else {
            "${model.turn} to move, for example f10 e10"
        }
    alerts = Str.join_with(List.keep_if([danger_text(model), model.notice], |line| line != ""), "\n")
    tail = if alerts == "" { "" } else { "\n${alerts}" }
    cpu_label = if model.cpu == "" { "off" } else { model.cpu }
    "${Str.join_with(rows, "\n")}\n   abcdefghijk\nturn=${model.turn} phase=${model.phase} cpu=${cpu_label}\n${status}\nscore (defenders) = ${score(model).to_str()} (material + king progress + king mobility)${tail}\n[CPU] [Undo] [Next] [Reset]\ncommands: cpu, cpu attackers, cpu off, undo, next, reset, help"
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
        { key: "cpu", value: RocJson.String(model.cpu) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "danger", value: RocJson.String(danger_text(model)) },
    ]),
)

wants : Model -> Str
wants = |_model| "{}"

## Version 1, extended with optional fields (cpu, history, notice):
## restore reads each field with a default, so a snapshot written before
## those fields existed still restores, and an older restore ignores them.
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
        { key: "cpu", value: RocJson.String(model.cpu) },
        { key: "history", value: RocJson.String(model.history) },
        { key: "notice", value: RocJson.String(model.notice) },
    ]),
)

restore : Str -> Model
restore = |text|
    match RocJson.decode(text) {
        Err(_) => init(0)
        Ok(doc) => {
            board = RocJson.get_string_or(doc, "board", "")
            seed = number_field(doc, "seed")
            turn = RocJson.get_string_or(doc, "turn", "")
            phase = RocJson.get_string_or(doc, "phase", "")
            winner = RocJson.get_string_or(doc, "winner", "")
            plies = number_field(doc, "plies")
            cpu_raw = RocJson.get_string_or(doc, "cpu", "")
            cpu = if cpu_raw == "attackers" or cpu_raw == "defenders" { cpu_raw } else { "" }
            history_raw = RocJson.get_string_or(doc, "history", "")
            history = if history_valid(history_raw) { history_raw } else { "" }
            notice_raw = RocJson.get_string_or(doc, "notice", "")
            notice = if List.len(Str.to_utf8(notice_raw)) <= 240 { notice_raw } else { "" }
            playing = phase == "playing" and winner == ""
            escaped = is_corner(find_king(board))
            finished = phase == "finished" and (
                (winner == "defenders" and (escaped or !has_any_move(board, "attackers")))
                or (winner == "attackers" and !escaped and (king_captured(board) or !has_any_move(board, "defenders")))
            )
            if valid_board(board) and (turn == "attackers" or turn == "defenders") and
                ((playing and !escaped) or finished) {
                { board, seed, turn, phase, winner, plies, cpu, history, notice }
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

## Undo history: whole boards back to back, each with its one king.
history_valid : Str -> Bool
history_valid = |history| {
    bytes = Str.to_utf8(history)
    List.len(bytes) % board_cells == 0 and history_chunks_valid(bytes, 0)
}

history_chunks_valid : List(U8), U64 -> Bool
history_chunks_valid = |bytes, offset|
    if offset >= List.len(bytes) {
        Bool.True
    } else {
        chunk = List.sublist(bytes, { start: offset, len: board_cells })
        List.all(chunk, |cell|
            cell == empty_cell or cell == attacker_cell or cell == defender_cell or cell == king_cell) and
        List.fold(chunk, 0, |total, cell| if cell == king_cell { total + 1 } else { total }) == 1 and
        history_chunks_valid(bytes, offset + board_cells)
    }

number_field : RocJson, Str -> U64
number_field = |doc, key|
    match RocJson.as_number(RocJson.get_or_null(doc, key)) {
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

## ---- CPU, undo, score, rematch and danger -----------------------------------

# "cpu" hands the defenders to the CPU; it answers the human's move inside
# the same update, legally, and the turn comes back to the human.
cpu_defenders_game : Model
cpu_defenders_game = mv(mv(init(7), "cpu"), "f10 e10")

expect {
    armed = mv(init(7), "cpu")
    armed.cpu == "defenders" and armed.turn == "attackers" and armed.board == opening_board
    and cpu_defenders_game.plies == 2 and cpu_defenders_game.turn == "attackers"
    and cpu_defenders_game.board != opening_move.board
    and count_cell(cpu_defenders_game.board, king_cell) == 1
    and count_cell(cpu_defenders_game.board, defender_cell) == 12
    and restore(snapshot(cpu_defenders_game)) == cpu_defenders_game
    and mv(cpu_defenders_game, "cpu off").cpu == ""
    and mv(cpu_defenders_game, "cpu off").board == cpu_defenders_game.board
}

# "cpu attackers" moves first, deterministically, before the human plays.
expect {
    opened = mv(init(7), "cpu attackers")
    opened.cpu == "attackers" and opened.plies == 1 and opened.turn == "defenders"
    and opened.board != opening_board and count_cell(opened.board, attacker_cell) == 24
    and opened == mv(init(7), "cpu attackers")
    and restore(snapshot(opened)) == opened
}

# Undo takes back one ply in hotseat and the whole round against the CPU.
expect {
    hotseat = mv(opening_move, "undo")
    versus = mv(cpu_defenders_game, "undo")
    hotseat.board == opening_board and hotseat.turn == "attackers" and hotseat.plies == 0
    and versus.board == opening_board and versus.turn == "attackers" and versus.plies == 0
    and versus.cpu == "defenders" and Str.contains(mv(init(7), "undo").notice, "Nothing to undo")
}

# A version-1 snapshot from before cpu/history/notice existed still restores.
expect restore("{\"version\":1,\"board\":\"${opening_board}\",\"seed\":7,\"turn\":\"attackers\",\"phase\":\"playing\",\"winner\":\"\",\"plies\":0}") == init(7)

# The live score is named in the view and carried in records; the opening
# material balances, so it starts at zero.
expect {
    score(init(0)) == 0
    and Str.contains(view(init(0)), "score (defenders) = 0")
    and Str.contains(records(init(0)), "\"score\":0")
    and Str.contains(records(init(0)), "\"cpu\":\"\"")
    and Str.contains(view(init(0)), "[CPU] [Undo] [Next] [Reset]")
    and Str.contains(mv(init(0), "help").notice, "cpu attackers")
}

# "next" waits for the finish, then rematches with the CPU side swapped:
# the CPU that defended now attacks, and moves at once.
expect {
    early = mv(cpu_defenders_game, "next")
    rematch = mv({ ..king_escapes, cpu: "defenders" }, "next")
    early.board == cpu_defenders_game.board and Str.contains(early.notice, "Finish this game first")
    and rematch.cpu == "attackers" and rematch.plies == 1 and rematch.turn == "defenders"
    and mv(king_escapes, "next").board == opening_board
}

# Danger: the king a rook-move from a corner, and surrounded on three sides.
expect {
    near = place([{ at: 1, piece: king_cell }, { at: 60, piece: attacker_cell }], "defenders")
    hemmed = place([{ at: 38, piece: king_cell }, { at: 27, piece: attacker_cell }, { at: 37, piece: attacker_cell }, { at: 39, piece: attacker_cell }], "attackers")
    Str.contains(view(near), "Danger: the king is one move from a corner!")
    and Str.contains(view(hemmed), "Danger: the king is surrounded on three sides!")
    and danger_text(init(0)) == ""
}
