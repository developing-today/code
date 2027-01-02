import lib.RocJson
import lib.Screen
import lib.Key
import lib.RocText
import primitives.OptionalCap
import primitives.Cohort

# Chess, as a Roc world program (slice 2 of #14862).
#
# The human plays white (bottom, moving toward row 0) against a
# deliberately weak AI playing black. Full chess rules as pure
# functions of (model, event): legal move generation including
# castling, en passant, promotion, check, checkmate, and stalemate.
# Pseudo-legal moves are generated per piece and filtered by king
# safety, so pins, discovered checks, and moving into check are all
# handled by the one filter.
#
# The AI starts weak on purpose (the issue's acceptance bar, same
# doctrine as checkers slice 1) and escalates with the level ladder:
# level 1 looks one ply ahead at captured material only, with jitter
# 0..40 and one random blunder draw in four; level 2 halves the
# opponent's best reply capture against the gain; level 3 subtracts
# it in full, pays for check and mate, and never blunders. No level
# has an opening book, so even the sharp AI is beatable.
#
# Everything is a pure function of (model, event): keystrokes are
# journaled like any other world input, the AI's randomness comes
# from a xorshift PRNG carried in the model, and the journal replays
# a game exactly. The AI replies inside the same `update` that
# completes the human's turn, so at rest it is always white to move.
#
# The frame is data: `view`/`layout` render a `Screen` and the shell
# paints it in whichever presentation mode the session negotiated
# (alternate, primary, or low-write text, #14936/#14937). The game
# never changes when the mode does.
#
# Arcade loop: checkmate the AI to win, score for captures, checks,
# promotion and the win itself, and level up (1 casual, 2 club,
# 3 sharp; losing eases the level back down). Score and level carry
# across new games, so a quarter feeds a ladder, not one board.
#
# Controls, declared as buttons in the view for the shared
# default-controls deck: [Up] [Down] [Left] [Right] [Select] move
# and confirm; [Hint] [Undo] [Resign] [Level] [New] are the core
# actions; [Prev] [Next] cycle a promotion. Keyboard still works:
# arrows/WASD, Enter/Space, H hint, U undo, X resign (twice),
# L level, R new game. Text aliases ("up", "[Up]", "hint",
# "resign", "reset", ...) canonicalise to those same logged keys,
# so journal replay and snapshots are unchanged by the spelling.
# UCI moves ("e2e4", "e7e8q") also still work.
#
# Two players over the id network (slice 3 of #14862): the world
# holds two seats, white and black. A participant's first key takes
# the first open seat, white before black; with both seats held, a
# third participant only watches. Turn order is the world's rule, not
# the screen's: keys from the side not to move, from a watcher, or from
# the host change nothing. An open seat is played by the weak AI, so
# one player alone gets the single-player game unchanged, and a player
# who leaves hands their side to the AI at once instead of stalling the
# game. Join and leave come from the `players` subscription; a seat
# shows the name its player joined with.
#
# Later slices of #14862: the three-machine demonstration.

Model : {
    local_only : Bool,
    phase : Str,
    winner : Str,
    board : Str,
    cursor : U64,
    selected : U64,
    sel : U64,
    promo : U64,
    promo_choice : U64,
    castling : U64,
    ep : U64,
    rng : U64,
    plies : U64,
    turn : Str,
    white : Seat,
    black : Seat,
    roster : List(Seat),
    note : Str,
    level : U64,
    score : U64,
    last : Str,
    has_prev : U64,
    prev_board : Str,
    prev_castling : U64,
    prev_ep : U64,
    prev_plies : U64,
    prev_rng : U64,
    prev_score : U64,
    prev_turn : Str,
    resign_arm : U64,
    refused_caps : List(Str),
    difficulty : Str,
}

## A seat, or a roster entry: a participant and the name they joined
## with. Participant 0 is the host, never a player, so a seat with pid
## 0 is open and the weak AI plays it.
Seat : { pid : U64, name : Str }

open_seat : Seat
open_seat = { pid: 0, name: "" }

## At most this many online participants are remembered for names.
max_roster : U64
max_roster = 32

## One move. `promo` is the piece byte to promote to, or 0 for an
## ordinary move. Everything else about a move — the captured piece,
## the castling rook, the en-passant victim, the new en-passant
## square — is derived from the position in `apply_move`.
Move : { from : U64, to : U64, promo : U8 }

## A position: the board plus the two pieces of state move legality
## needs beyond it (castling rights, en-passant target).
Pos : { board : Str, castling : U64, ep : U64 }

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

# --- board basics ------------------------------------------------------------
#
# The board is a 64-byte string, row-major, row 0 at the top (rank 8,
# black's home rows) and row 7 at the bottom (rank 1, white's).
# Bytes: '.' empty; white pieces are uppercase 'K', 'Q', 'R', 'B',
# 'N', 'P'; black pieces are the lowercase twins.

empty_cell : U8
empty_cell = 46

board_from_rows : List(Str) -> Str
board_from_rows = |rows| List.fold(rows, "", |acc, row| Str.concat(acc, row))

start_board : Str
start_board = board_from_rows([
    "rnbqkbnr",
    "pppppppp",
    "........",
    "........",
    "........",
    "........",
    "PPPPPPPP",
    "RNBQKBNR",
])

## Castling rights bitmask: 1 = white kingside, 2 = white queenside,
## 4 = black kingside, 8 = black queenside. The opening position
## holds all four; `ep` is the en-passant target square index, or 64
## when no pawn has just double-pushed.
start_pos : Pos
start_pos = { board: start_board, castling: 15, ep: 64 }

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
        Ok(updated) =>
            match Str.from_utf8(updated) {
                Ok(text) => text
                Err(_) => start_board
            }

        Err(_) =>
            match Str.from_utf8(cells) {
                Ok(text) => text
                Err(_) => start_board
            }
    }
}

is_white : U8 -> Bool
is_white = |cell| cell == 75 or cell == 81 or cell == 82 or cell == 66 or cell == 78 or cell == 80

is_black : U8 -> Bool
is_black = |cell| cell == 107 or cell == 113 or cell == 114 or cell == 98 or cell == 110 or cell == 112

is_pawn : U8 -> Bool
is_pawn = |cell| cell == 80 or cell == 112

side_of : U8 -> Str
side_of = |cell|
    if is_white(cell) {
        "white"
    } else if is_black(cell) {
        "black"
    } else {
        ""
    }

enemy_of : Str -> Str
enemy_of = |side| if side == "white" { "black" } else { "white" }

king_byte : Str -> U8
king_byte = |side| if side == "white" { 75 } else { 107 }

count_side : Str, Str -> U64
count_side = |board, side|
    List.fold(Str.to_utf8(board), 0, |acc, cell|
        if side_of(cell) == side {
            acc + 1
        } else {
            acc
        })

## The indices of every piece belonging to a side.
side_indices : Str, Str -> List(U64)
side_indices = |board, side|
    List.fold(
        List.map_with_index(Str.to_utf8(board), |cell, index| { cell: cell, index: index }),
        [],
        |acc, entry|
            if side_of(entry.cell) == side {
                List.append(acc, entry.index)
            } else {
                acc
            },
    )

## One step in one of the eight compass directions, as tags:
## 0 = N, 1 = NE, 2 = E, 3 = SE, 4 = S, 5 = SW, 6 = W, 7 = NW
## (north = toward row 0, white's direction of travel).
step_rc : U64, U64 -> Try(U64, {})
step_rc = |index, dir| {
    row = index / 8
    col = index % 8
    if dir == 0 and row > 0 {
        Ok(index - 8)
    } else if dir == 1 and row > 0 and col < 7 {
        Ok(index - 7)
    } else if dir == 2 and col < 7 {
        Ok(index + 1)
    } else if dir == 3 and row < 7 and col < 7 {
        Ok(index + 9)
    } else if dir == 4 and row < 7 {
        Ok(index + 8)
    } else if dir == 5 and row < 7 and col > 0 {
        Ok(index + 7)
    } else if dir == 6 and col > 0 {
        Ok(index - 1)
    } else if dir == 7 and row > 0 and col > 0 {
        Ok(index - 9)
    } else {
        Err({})
    }
}

## One knight jump, as tags 0..7 in reading order of (dr, dc):
## (-2,-1), (-2,+1), (-1,-2), (-1,+2), (+1,-2), (+1,+2), (+2,-1), (+2,+1).
knight_step : U64, U64 -> Try(U64, {})
knight_step = |index, tag| {
    row = index / 8
    col = index % 8
    if tag == 0 and row >= 2 and col >= 1 {
        Ok(index - 17)
    } else if tag == 1 and row >= 2 and col <= 6 {
        Ok(index - 15)
    } else if tag == 2 and row >= 1 and col >= 2 {
        Ok(index - 10)
    } else if tag == 3 and row >= 1 and col <= 5 {
        Ok(index - 6)
    } else if tag == 4 and row <= 6 and col >= 2 {
        Ok(index + 6)
    } else if tag == 5 and row <= 6 and col <= 5 {
        Ok(index + 10)
    } else if tag == 6 and row <= 5 and col >= 1 {
        Ok(index + 15)
    } else if tag == 7 and row <= 5 and col <= 6 {
        Ok(index + 17)
    } else {
        Err({})
    }
}

knight_targets : U64 -> List(U64)
knight_targets = |index|
    List.fold([0, 1, 2, 3, 4, 5, 6, 7], [], |acc, tag|
        match knight_step(index, tag) {
            Ok(sq) => List.append(acc, sq)
            Err(_) => acc
        })

# --- attack detection ----------------------------------------------------------

## Walk a ray from `from` in direction `dir`: the ray attacks through
## empty squares and stops at the first piece; it is an attack if
## that piece is one of the two attacker bytes.
ray_attacked : Str, U64, U64, U8, U8 -> Bool
ray_attacked = |board, from, dir, a, b|
    match step_rc(from, dir) {
        Err(_) => Bool.False
        Ok(next) => {
            cell = cell_at(board, next)
            if cell == empty_cell {
                ray_attacked(board, next, dir, a, b)
            } else {
                cell == a or cell == b
            }
        }
    }

## Is `square` attacked by any piece of side `by_side`?
is_attacked : Str, U64, Str -> Bool
is_attacked = |board, square, by_side| {
    row = square / 8
    col = square % 8
    pawn = if by_side == "white" { 80 } else { 112 }
    knight = if by_side == "white" { 78 } else { 110 }
    king = king_byte(by_side)
    bishop = if by_side == "white" { 66 } else { 98 }
    rook = if by_side == "white" { 82 } else { 114 }
    queen = if by_side == "white" { 81 } else { 113 }
    # A white pawn attacks one row up, so it sits one row below its
    # target; a black pawn sits one row above.
    pawn_hit =
        if by_side == "white" {
            (row < 7 and col > 0 and cell_at(board, square + 7) == pawn)
            or (row < 7 and col < 7 and cell_at(board, square + 9) == pawn)
        } else {
            (row > 0 and col > 0 and cell_at(board, square - 9) == pawn)
            or (row > 0 and col < 7 and cell_at(board, square - 7) == pawn)
        }
    knight_hit = List.any(knight_targets(square), |sq| cell_at(board, sq) == knight)
    king_hit = List.any([0, 1, 2, 3, 4, 5, 6, 7], |dir|
        match step_rc(square, dir) {
            Ok(sq) => cell_at(board, sq) == king
            Err(_) => Bool.False
        })
    diag_hit = List.any([1, 3, 5, 7], |dir| ray_attacked(board, square, dir, bishop, queen))
    line_hit = List.any([0, 2, 4, 6], |dir| ray_attacked(board, square, dir, rook, queen))
    pawn_hit or knight_hit or king_hit or diag_hit or line_hit
}

king_index : Str, Str -> U64
king_index = |board, side|
    List.fold(
        List.map_with_index(Str.to_utf8(board), |cell, index| { cell: cell, index: index }),
        64,
        |acc, entry|
            if entry.cell == king_byte(side) {
                entry.index
            } else {
                acc
            },
    )

in_check : Str, Str -> Bool
in_check = |board, side| is_attacked(board, king_index(board, side), enemy_of(side))

# --- move generation -----------------------------------------------------------

## Append a pawn move, expanding a move onto the promotion rank into
## the four promotion choices.
add_pawn_move : List(Move), U64, U64, Str -> List(Move)
add_pawn_move = |acc, from, to, side| {
    promo_row = if side == "white" { 0 } else { 7 }
    if to / 8 == promo_row {
        promos = if side == "white" { [81, 82, 66, 78] } else { [113, 114, 98, 110] }
        List.fold(promos, acc, |inner, promo| List.append(inner, { from: from, to: to, promo: promo }))
    } else {
        List.append(acc, { from: from, to: to, promo: 0 })
    }
}

pawn_moves : Pos, U64, Str -> List(Move)
pawn_moves = |pos, index, side| {
    row = index / 8
    col = index % 8
    if side == "white" {
        pushed =
            if row > 0 and cell_at(pos.board, index - 8) == empty_cell {
                one = add_pawn_move([], index, index - 8, side)
                if row == 6 and cell_at(pos.board, index - 16) == empty_cell {
                    List.append(one, { from: index, to: index - 16, promo: 0 })
                } else {
                    one
                }
            } else {
                []
            }
        captures = List.fold([0, 1], pushed, |acc, which| {
            diag =
                if which == 0 and col > 0 {
                    index - 9
                } else if which == 1 and col < 7 {
                    index - 7
                } else {
                    64
                }
            if diag < 64 and (side_of(cell_at(pos.board, diag)) == "black" or diag == pos.ep) {
                add_pawn_move(acc, index, diag, side)
            } else {
                acc
            }
        })
        captures
    } else {
        pushed =
            if row < 7 and cell_at(pos.board, index + 8) == empty_cell {
                one = add_pawn_move([], index, index + 8, side)
                if row == 1 and cell_at(pos.board, index + 16) == empty_cell {
                    List.append(one, { from: index, to: index + 16, promo: 0 })
                } else {
                    one
                }
            } else {
                []
            }
        captures = List.fold([0, 1], pushed, |acc, which| {
            diag =
                if which == 0 and col > 0 {
                    index + 7
                } else if which == 1 and col < 7 {
                    index + 9
                } else {
                    64
                }
            if diag < 64 and (side_of(cell_at(pos.board, diag)) == "white" or diag == pos.ep) {
                add_pawn_move(acc, index, diag, side)
            } else {
                acc
            }
        })
        captures
    }
}

## Leaper moves (knight, king): every target square that is empty or
## holds an enemy.
leaper_moves : Str, U64, Str, List(U64) -> List(Move)
leaper_moves = |board, index, side, squares|
    List.fold(squares, [], |acc, sq| {
        occupant = side_of(cell_at(board, sq))
        if occupant == "" or occupant == enemy_of(side) {
            List.append(acc, { from: index, to: sq, promo: 0 })
        } else {
            acc
        }
    })

king_steps : U64 -> List(U64)
king_steps = |index|
    List.fold([0, 1, 2, 3, 4, 5, 6, 7], [], |acc, dir|
        match step_rc(index, dir) {
            Ok(sq) => List.append(acc, sq)
            Err(_) => acc
        })

## Slider moves (bishop, rook, queen): walk each ray until the edge
## or the first piece; an enemy piece is a capture and ends the ray.
slider_moves : Str, U64, Str, List(U64) -> List(Move)
slider_moves = |board, index, side, dirs|
    List.fold(dirs, [], |acc, dir| ray_moves(board, index, index, side, dir, acc))

ray_moves : Str, U64, U64, Str, U64, List(Move) -> List(Move)
ray_moves = |board, from, at, side, dir, acc|
    match step_rc(at, dir) {
        Err(_) => acc
        Ok(next) => {
            occupant = side_of(cell_at(board, next))
            if occupant == "" {
                ray_moves(board, from, next, side, dir, List.append(acc, { from: from, to: next, promo: 0 }))
            } else if occupant == enemy_of(side) {
                List.append(acc, { from: from, to: next, promo: 0 })
            } else {
                acc
            }
        }
    }

## Castling, when the rights bit stands: king and rook unmoved (the
## bit is exactly that record), the squares between empty, and the
## king's path — origin, transit, destination — under no attack.
castle_moves : Pos, Str -> List(Move)
castle_moves = |pos, side| {
    home = if side == "white" { 60 } else { 4 }
    if cell_at(pos.board, home) != king_byte(side) {
        []
    } else {
        enemy = enemy_of(side)
        ks_bit = if side == "white" { 1 } else { 4 }
        qs_bit = if side == "white" { 2 } else { 8 }
        rook = if side == "white" { 82 } else { 114 }
        kingside =
            if (pos.castling % (ks_bit * 2)) / ks_bit == 1
            and cell_at(pos.board, home + 3) == rook
            and cell_at(pos.board, home + 1) == empty_cell
            and cell_at(pos.board, home + 2) == empty_cell
            and !is_attacked(pos.board, home, enemy)
            and !is_attacked(pos.board, home + 1, enemy)
            and !is_attacked(pos.board, home + 2, enemy) {
                [{ from: home, to: home + 2, promo: 0 }]
            } else {
                []
            }
        queenside =
            if (pos.castling % (qs_bit * 2)) / qs_bit == 1
            and cell_at(pos.board, home - 4) == rook
            and cell_at(pos.board, home - 1) == empty_cell
            and cell_at(pos.board, home - 2) == empty_cell
            and cell_at(pos.board, home - 3) == empty_cell
            and !is_attacked(pos.board, home, enemy)
            and !is_attacked(pos.board, home - 1, enemy)
            and !is_attacked(pos.board, home - 2, enemy) {
                [{ from: home, to: home - 2, promo: 0 }]
            } else {
                []
            }
        List.concat(kingside, queenside)
    }
}

piece_moves : Pos, U64, U8, Str -> List(Move)
piece_moves = |pos, index, piece, side|
    if is_pawn(piece) {
        pawn_moves(pos, index, side)
    } else if piece == 78 or piece == 110 {
        leaper_moves(pos.board, index, side, knight_targets(index))
    } else if piece == 75 or piece == 107 {
        List.concat(leaper_moves(pos.board, index, side, king_steps(index)), castle_moves(pos, side))
    } else if piece == 66 or piece == 98 {
        slider_moves(pos.board, index, side, [1, 3, 5, 7])
    } else if piece == 82 or piece == 114 {
        slider_moves(pos.board, index, side, [0, 2, 4, 6])
    } else {
        slider_moves(pos.board, index, side, [0, 1, 2, 3, 4, 5, 6, 7])
    }

pseudo_moves : Pos, Str -> List(Move)
pseudo_moves = |pos, side|
    List.fold(side_indices(pos.board, side), [], |acc, index|
        List.concat(acc, piece_moves(pos, index, cell_at(pos.board, index), side)))

## Apply a move, deriving everything the move record does not carry:
## the en-passant victim (a pawn moving diagonally onto the empty
## en-passant square), the castling rook, the new castling rights
## (king moves, rook moves, and rooks captured on their home squares
## all clear bits), and the new en-passant target (set exactly by a
## double push).
apply_move : Pos, Move -> Pos
apply_move = |pos, move| {
    piece = cell_at(pos.board, move.from)
    captured_cell = cell_at(pos.board, move.to)
    ep_victim =
        if is_pawn(piece) and pos.ep < 64 and move.to == pos.ep and captured_cell == empty_cell and (move.to % 8) != (move.from % 8) {
            (move.from / 8) * 8 + (move.to % 8)
        } else {
            64
        }
    cleared = set_cell(pos.board, move.from, empty_cell)
    victim_cleared = if ep_victim < 64 { set_cell(cleared, ep_victim, empty_cell) } else { cleared }
    placed = if move.promo != 0 { move.promo } else { piece }
    landed = set_cell(victim_cleared, move.to, placed)
    rook_moved =
        if (piece == 75 or piece == 107) and move.to == move.from + 2 {
            set_cell(set_cell(landed, move.from + 3, empty_cell), move.from + 1, cell_at(landed, move.from + 3))
        } else if (piece == 75 or piece == 107) and move.from >= 2 and move.to == move.from - 2 {
            set_cell(set_cell(landed, move.from - 4, empty_cell), move.from - 1, cell_at(landed, move.from - 4))
        } else {
            landed
        }
    rights0 =
        if piece == 75 {
            U64.bitwise_and(pos.castling, 12)
        } else if piece == 107 {
            U64.bitwise_and(pos.castling, 3)
        } else {
            pos.castling
        }
    rights1 = if move.from == 63 or move.to == 63 { U64.bitwise_and(rights0, 14) } else { rights0 }
    rights2 = if move.from == 56 or move.to == 56 { U64.bitwise_and(rights1, 13) } else { rights1 }
    rights3 = if move.from == 7 or move.to == 7 { U64.bitwise_and(rights2, 11) } else { rights2 }
    rights4 = if move.from == 0 or move.to == 0 { U64.bitwise_and(rights3, 7) } else { rights3 }
    new_ep =
        if piece == 80 and move.from >= 16 and move.to == move.from - 16 {
            move.from - 8
        } else if piece == 112 and move.to == move.from + 16 {
            move.from + 8
        } else {
            64
        }
    { board: rook_moved, castling: rights4, ep: new_ep }
}

## All legal moves for a side: pseudo-legal moves that do not leave
## the side's own king under attack.
legal_moves : Pos, Str -> List(Move)
legal_moves = |pos, side|
    List.keep_if(pseudo_moves(pos, side), |move| !in_check(apply_move(pos, move).board, side))

## The state of the game for the side to move.
## K vs K, or K+minor vs K, can never mate: an automatic draw so the
## game always terminates.
insufficient_material : Str -> Bool
insufficient_material = |board| {
    others = List.keep_if(Str.to_utf8(board), |cell| cell != 46 and cell != 75 and cell != 107)
    List.len(others) == 0
    or (List.len(others) == 1 and match List.first(others) {
        Ok(cell) => cell == 66 or cell == 98 or cell == 78 or cell == 110
        Err(_) => Bool.False
    })
}

position_status : Pos, Str -> Str
position_status = |pos, side|
    if insufficient_material(pos.board) {
        "draw"
    } else if List.is_empty(legal_moves(pos, side)) {
        if in_check(pos.board, side) {
            "checkmate"
        } else {
            "stalemate"
        }
    } else {
        "playing"
    }

# --- lifecycle ---------------------------------------------------------------

init : U64 -> Model
init = |seed| {
    rng = if seed == 0 { 2685821657736338717 } else { seed }
    {
        local_only: seed == 18446744073709551615,
        phase: "playing",
        winner: "",
        board: start_board,
        cursor: 52,
        selected: 0,
        sel: 0,
        promo: 0,
        promo_choice: 0,
        castling: 15,
        ep: 64,
        rng: rng,
        plies: 0,
        turn: "white",
        white: open_seat,
        black: open_seat,
        roster: [],
        note: "",
        level: 1,
        score: 0,
        last: "",
        has_prev: 0,
        prev_board: start_board,
        prev_castling: 15,
        prev_ep: 64,
        prev_plies: 0,
        prev_rng: rng,
        prev_score: 0,
        prev_turn: "white",
        resign_arm: 0,
        refused_caps: [],
        difficulty: "normal",
    }
}

## A new game on the same seats. If only black has a player, the AI
## opens for white at once.
restart : Model -> Model
restart = |model| ai_fill({ ..init(xorshift(model.rng)), local_only: model.local_only, white: model.white, black: model.black, roster: model.roster, level: model.level, score: model.score })

model_pos : Model -> Pos
model_pos = |model| { board: model.board, castling: model.castling, ep: model.ep }

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, note: cap_res.notice }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, pid, ev|
    match RocJson.decode(ev) {
        Ok(event) =>
            match RocJson.get(event, "cap") {
                Ok(cap_value) =>
                    match RocJson.as_string(cap_value) {
                        Ok(name) => if pid == 0 and !model.local_only and name == "players" { presence(model, event) } else { model }
                        Err(_) => input(model, pid, ev)
                    }

                Err(_) => input(model, pid, ev)
            }

        Err(_) => input(model, pid, ev)
    }

## Participant input: supports UCI algebraic moves (e.g. "e2e4", "e7e8q"),
## button/text aliases canonicalised to logged keys, and raw terminal
## keystrokes decoded into cursor controls. The host
## (participant 0) never plays. A participant without a seat takes the
## first open one; with both seats held their inputs change nothing, and
## so do inputs from the side not to move.
input : Model, U64, Str -> Model
input = |model, pid, ev|
    if pid == 0 {
        model
    } else {
        seated = claim(model, pid)
        side = seat_side(seated, pid)
        if side == "" {
            model
        } else if RocText.trim(ev) == "resign" and seated.phase == "playing" {
            { ..seated, phase: "resigned", winner: enemy_of(side) }
        } else if seated.phase == "playing" and side != seated.turn {
            seated
        } else {
            trimmed = RocText.trim(ev)
            canonical = canonical_alias(trimmed)
            if canonical != "" {
                List.fold(Key.parse(canonical), seated, |current, key|
                    if current.phase == "playing" and current.turn != side {
                        current
                    } else {
                        apply_key(current, key)
                    })
            } else {
                match parse_uci_move(trimmed, side) {
                    Ok(uci) =>
                        if seated.phase == "playing" {
                            apply_uci_move(seated, side, uci)
                        } else {
                            seated
                        }

                    Err(_) =>
                        List.fold(Key.parse(ev), seated, |current, key|
                            if current.phase == "playing" and current.turn != side {
                                current
                            } else {
                                apply_key(current, key)
                            })
                }
            }
        }
    }

## Text aliases for the declared buttons and core actions, mapped to
## the one logged key each button means. An alias and its key produce
## the identical model, so replay never depends on the spelling.
canonical_alias : Str -> Str
canonical_alias = |text|
    if text == "up" or text == "Up" or text == "UP" or text == "[Up]" or text == "[up]" {
        "w"
    } else if text == "down" or text == "Down" or text == "DOWN" or text == "[Down]" or text == "[down]" {
        "s"
    } else if text == "left" or text == "Left" or text == "LEFT" or text == "[Left]" or text == "[left]" or text == "prev" or text == "Prev" or text == "[Prev]" or text == "[prev]" {
        "a"
    } else if text == "right" or text == "Right" or text == "RIGHT" or text == "[Right]" or text == "[right]" or text == "next" or text == "Next" or text == "[Next]" or text == "[next]" {
        "d"
    } else if text == "select" or text == "Select" or text == "SELECT" or text == "[Select]" or text == "[select]" or text == "enter" or text == "Enter" or text == "confirm" or text == "Confirm" {
        " "
    } else if text == "hint" or text == "Hint" or text == "HINT" or text == "[Hint]" or text == "[hint]" {
        "h"
    } else if text == "undo" or text == "Undo" or text == "UNDO" or text == "[Undo]" or text == "[undo]" or text == "takeback" or text == "Takeback" {
        "u"
    } else if text == "resign" or text == "Resign" or text == "RESIGN" or text == "[Resign]" or text == "[resign]" {
        "x"
    } else if text == "level" or text == "Level" or text == "LEVEL" or text == "[Level]" or text == "[level]" or text == "difficulty" or text == "Difficulty" {
        "l"
    } else if text == "new" or text == "New" or text == "NEW" or text == "[New]" or text == "[new]" or text == "restart" or text == "Restart" or text == "reset" or text == "RESET" or text == "Reset" {
        "r"
    } else {
        ""
    }

apply_uci_move : Model, Str, Move -> Model
apply_uci_move = |model, side, uci| {
    legal = legal_moves(model_pos(model), side)
    exact = List.keep_if(legal, |m| m.from == uci.from and m.to == uci.to and (uci.promo == 0 or m.promo == uci.promo))
    chosen_opt =
        if uci.promo == 0 {
            queen_byte = if side == "white" { 81 } else { 113 }
            match List.first(List.keep_if(exact, |m| m.promo == 0 or m.promo == queen_byte)) {
                Ok(m) => Ok(m)
                Err(_) => List.first(exact)
            }
        } else {
            List.first(exact)
        }
    match chosen_opt {
        Ok(chosen) => {
            after = apply_move(model_pos(model), chosen)
            complete_turn(model, { ..model, board: after.board, castling: after.castling, ep: after.ep, selected: 0, promo: 0, plies: model.plies + 1 }, chosen)
        }

        Err(_) => { ..model, note: "illegal move - try e2e4 form", resign_arm: 0 }
    }
}

parse_uci_move : Str, Str -> Try(Move, {})
parse_uci_move = |text, side| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n == 4 or n == 5 {
        f1 = List.get(bytes, 0) ?? 0
        r1 = List.get(bytes, 1) ?? 0
        f2 = List.get(bytes, 2) ?? 0
        r2 = List.get(bytes, 3) ?? 0
        if is_file(f1) and is_rank(r1) and is_file(f2) and is_rank(r2) {
            from_sq = (56 - r1).to_u64() * 8 + (f1 - 97).to_u64()
            to_sq = (56 - r2).to_u64() * 8 + (f2 - 97).to_u64()
            if n == 4 {
                Ok({ from: from_sq, to: to_sq, promo: 0 })
            } else {
                p = List.get(bytes, 4) ?? 0
                match parse_promo_char(p, side) {
                    Ok(pb) => Ok({ from: from_sq, to: to_sq, promo: pb })
                    Err(_) => Err({})
                }
            }
        } else {
            Err({})
        }
    } else {
        Err({})
    }
}

is_file : U8 -> Bool
is_file = |b| b >= 97 and b <= 104

is_rank : U8 -> Bool
is_rank = |b| b >= 49 and b <= 56

parse_promo_char : U8, Str -> Try(U8, {})
parse_promo_char = |b, side| {
    white_b =
        if b == 113 or b == 81 {
            81
        } else if b == 114 or b == 82 {
            82
        } else if b == 98 or b == 66 {
            66
        } else if b == 110 or b == 78 {
            78
        } else {
            0
        }
    if white_b == 0 {
        Err({})
    } else if side == "white" {
        Ok(white_b)
    } else {
        Ok(white_b + 32)
    }
}

## Seat a participant in the first open seat, white before black. A
## participant already seated, or arriving with both seats held, leaves
## the seats as they are.
claim : Model, U64 -> Model
claim = |model, pid|
    if model.white.pid == pid or model.black.pid == pid {
        model
    } else if model.white.pid == 0 {
        { ..model, white: { pid: pid, name: roster_name(model, pid) } }
    } else if model.black.pid == 0 {
        { ..model, black: { pid: pid, name: roster_name(model, pid) } }
    } else {
        model
    }

## The side a participant plays, or "" for a watcher or the host.
seat_side : Model, U64 -> Str
seat_side = |model, pid|
    if pid != 0 and model.white.pid == pid {
        "white"
    } else if pid != 0 and model.black.pid == pid {
        "black"
    } else {
        ""
    }

seat_of : Model, Str -> Seat
seat_of = |model, side| if side == "white" { model.white } else { model.black }

roster_name : Model, U64 -> Str
roster_name = |model, pid|
    match List.first(List.keep_if(model.roster, |entry| entry.pid == pid)) {
        Ok(entry) => entry.name
        Err(_) => "p${pid.to_str()}"
    }

# --- presence ------------------------------------------------------------------

## Host presence events from the `players` subscription:
## `{"cap":"players","event":"joined"|"left","participant":{"id":..,"name":..}}`.
presence = |model, event| {
    part = field(event, "participant")
    pid = num_field(part, "id", 0)
    kind = string_field(event, "event")
    if pid == 0 {
        model
    } else if kind == "joined" {
        joined(model, pid, sanitize(string_field(part, "name")))
    } else if kind == "left" {
        left(model, pid)
    } else {
        model
    }
}

## Remember the participant's name and seat them in the first open seat
## (white before black) if not already seated.
joined : Model, U64, Str -> Model
joined = |model, pid, name| {
    shown = if name == "" { "p${pid.to_str()}" } else { name }
    others = List.keep_if(model.roster, |entry| entry.pid != pid)
    kept = if List.len(others) >= max_roster { List.drop_first(others, 1) } else { others }
    with_roster = {
        ..model,
        roster: List.append(kept, { pid: pid, name: shown }),
        white: rename(model.white, pid, shown),
        black: rename(model.black, pid, shown),
    }
    claim(with_roster, pid)
}

rename : Seat, U64, Str -> Seat
rename = |seat, pid, name| if seat.pid == pid { { pid: pid, name: name } } else { seat }

## A player who leaves opens their seat and says so on the board; if it
## was their move and the other side still has a player, the AI moves
## for them at once, so the game neither stalls nor loses its place. A
## pending promotion choice is dropped with the player who opened it.
left : Model, U64 -> Model
left = |model, pid| {
    base = { ..model, roster: List.keep_if(model.roster, |entry| entry.pid != pid) }
    if model.white.pid == pid {
        ai_fill({ ..base, white: open_seat, note: "white left: AI plays white", selected: 0, promo: 0, has_prev: 0, resign_arm: 0 })
    } else if model.black.pid == pid {
        ai_fill({ ..base, black: open_seat, note: "black left: AI plays black", selected: 0, promo: 0, has_prev: 0, resign_arm: 0 })
    } else {
        base
    }
}

apply_key : Model, Key -> Model
apply_key = |model, key|
    if model.phase == "playing" {
        if model.promo == 1 {
            match key {
                Left | Char("a") | Char("A") => { ..model, promo_choice: (model.promo_choice + 3) % 4, resign_arm: 0 }
                Right | Char("d") | Char("D") => { ..model, promo_choice: (model.promo_choice + 1) % 4, resign_arm: 0 }
                Enter | Char(" ") => confirm_promo(model)
                Char("r") | Char("R") => restart(model)
                Char("x") | Char("X") => resign_press(model)
                Char("u") | Char("U") => undo_press(model)
                _ => { ..model, resign_arm: 0 }
            }
        } else {
            match key {
                Up | Char("w") | Char("W") => move_cursor(model, 0)
                Right | Char("d") | Char("D") => move_cursor(model, 1)
                Down | Char("s") | Char("S") => move_cursor(model, 2)
                Left | Char("a") | Char("A") => move_cursor(model, 3)
                Enter | Char(" ") => confirm(model)
                Char("h") | Char("H") => hint_press(model)
                Char("u") | Char("U") => undo_press(model)
                Char("x") | Char("X") => resign_press(model)
                Char("l") | Char("L") => level_press(model)
                Char("r") | Char("R") => restart(model)
                _ => model
            }
        }
    } else {
        match key {
            Enter | Char("r") | Char("R") => restart(model)
            Char("u") | Char("U") => undo_press(model)
            _ => model
        }
    }

move_cursor : Model, U64 -> Model
move_cursor = |model, dir| {
    row = model.cursor / 8
    col = model.cursor % 8
    if dir == 0 and row > 0 {
        { ..model, cursor: model.cursor - 8, note: "", resign_arm: 0 }
    } else if dir == 2 and row < 7 {
        { ..model, cursor: model.cursor + 8, note: "", resign_arm: 0 }
    } else if dir == 3 and col > 0 {
        { ..model, cursor: model.cursor - 1, note: "", resign_arm: 0 }
    } else if dir == 1 and col < 7 {
        { ..model, cursor: model.cursor + 1, note: "", resign_arm: 0 }
    } else {
        { ..model, note: "edge of the board", resign_arm: 0 }
    }
}

## [Hint]: the sharp (level-3) move for the side to move, pre-selected
## so [Select] plays it. Costs 10 points; never consumes the AI's rng,
## so asking for help does not reshuffle the reply.
hint_press : Model -> Model
hint_press = |model| {
    moves = legal_moves(model_pos(model), model.turn)
    match List.first(moves) {
        Err(_) => { ..model, note: "no legal move to hint", resign_arm: 0 }
        Ok(first) => {
            scored = List.fold(moves, { move: first, score: score_move_level(model_pos(model), first, 3, model.turn) }, |acc, move| {
                score = score_move_level(model_pos(model), move, 3, model.turn)
                if score > acc.score {
                    { move: move, score: score }
                } else {
                    acc
                }
            })
            best = scored.move
            {
                ..model,
                selected: 1,
                sel: best.from,
                cursor: best.to,
                promo: 0,
                score: if model.score >= 10 { model.score - 10 } else { 0 },
                note: "hint ${move_name(best)}: [Select] plays it (-10)",
                resign_arm: 0,
            }
        }
    }
}

## [Undo]: take back the last human move and the AI reply to it, by
## restoring the checkpoint taken just before that human move.
undo_press : Model -> Model
undo_press = |model|
    if model.has_prev == 0 {
        { ..model, note: "nothing to undo yet", resign_arm: 0 }
    } else {
        {
            ..model,
            phase: "playing",
            winner: "",
            board: model.prev_board,
            castling: model.prev_castling,
            ep: model.prev_ep,
            plies: model.prev_plies,
            rng: model.prev_rng,
            score: model.prev_score,
            turn: model.prev_turn,
            selected: 0,
            promo: 0,
            has_prev: 0,
            last: "",
            note: "undone - ${model.prev_turn} to move",
            resign_arm: 0,
        }
    }

## [Resign] is two presses, so a stray button cannot end the game.
resign_press : Model -> Model
resign_press = |model|
    if model.resign_arm == 1 {
        finish({ ..model, selected: 0, promo: 0, resign_arm: 0, note: "" }, "resigned", enemy_of(model.turn))
    } else {
        { ..model, resign_arm: 1, note: "press [Resign] again to resign" }
    }

level_name : U64 -> Str
level_name = |level|
    if level == 2 {
        "club"
    } else if level == 3 {
        "sharp"
    } else {
        "casual"
    }

## [Level] cycles the AI strength for the next AI move.
level_press : Model -> Model
level_press = |model| {
    next = model.level % 3 + 1
    { ..model, level: next, note: "level ${next.to_str()} (${level_name(next)}) AI", resign_arm: 0 }
}

square_name : U64 -> Str
square_name = |index| {
    file = List.get(["a", "b", "c", "d", "e", "f", "g", "h"], index % 8) ?? "?"
    "${file}${(8 - index / 8).to_str()}"
}

move_name : Move -> Str
move_name = |move| {
    suffix =
        if move.promo == 81 or move.promo == 113 {
            "=Q"
        } else if move.promo == 82 or move.promo == 114 {
            "=R"
        } else if move.promo == 66 or move.promo == 98 {
            "=B"
        } else if move.promo == 78 or move.promo == 110 {
            "=N"
        } else {
            ""
        }
    "${square_name(move.from)}-${square_name(move.to)}${suffix}"
}

## Enter/Space: select a piece of the side to move under the cursor,
## deselect it by confirming on it again, or confirm the landing square
## under the cursor. A landing on the promotion rank opens the
## promotion choice instead of moving at once.
confirm : Model -> Model
confirm = |model|
    if model.phase != "playing" {
        restart(model)
    } else if model.selected == 0 {
        if side_of(cell_at(model.board, model.cursor)) == model.turn and List.any(legal_moves(model_pos(model), model.turn), |move| move.from == model.cursor) {
            { ..model, selected: 1, sel: model.cursor, note: "", resign_arm: 0 }
        } else if side_of(cell_at(model.board, model.cursor)) == model.turn {
            { ..model, note: "that piece has no legal move", resign_arm: 0 }
        } else {
            { ..model, note: "pick one of ${model.turn}'s pieces first", resign_arm: 0 }
        }
    } else if model.cursor == model.sel {
        { ..model, selected: 0, note: "", resign_arm: 0 }
    } else if side_of(cell_at(model.board, model.cursor)) == model.turn and List.any(legal_moves(model_pos(model), model.turn), |move| move.from == model.cursor) {
        { ..model, selected: 1, sel: model.cursor, note: "", resign_arm: 0 }
    } else {
        candidates = List.keep_if(legal_moves(model_pos(model), model.turn), |move| move.from == model.sel and move.to == model.cursor)
        if List.is_empty(candidates) {
            { ..model, note: "illegal landing for that piece", resign_arm: 0 }
        } else if List.any(candidates, |move| move.promo != 0) {
            { ..model, promo: 1, promo_choice: 0, note: "choose promotion: [Prev] [Next] [Select]", resign_arm: 0 }
        } else {
            chosen = first_or_empty(candidates)
            after = apply_move(model_pos(model), chosen)
            complete_turn(model, { ..model, board: after.board, castling: after.castling, ep: after.ep, selected: 0, plies: model.plies + 1 }, chosen)
        }
    }

## The promotion choice is confirmed: play the pending move with the
## cycled-to promotion piece.
confirm_promo : Model -> Model
confirm_promo = |model| {
    wanted = promo_byte(model.promo_choice, model.turn)
    candidates = List.keep_if(
        legal_moves(model_pos(model), model.turn),
        |move| move.from == model.sel and move.to == model.cursor and move.promo == wanted,
    )
    match List.first(candidates) {
        Ok(chosen) => {
            after = apply_move(model_pos(model), chosen)
            complete_turn(model, { ..model, board: after.board, castling: after.castling, ep: after.ep, selected: 0, promo: 0, plies: model.plies + 1 }, chosen)
        }

        Err(_) => { ..model, promo: 0 }
    }
}

## The promotion piece for a side: white's uppercase byte, or its
## lowercase twin (32 higher) for black.
promo_byte : U64, Str -> U8
promo_byte = |choice, side| {
    white_byte =
        if choice == 0 {
            81
        } else if choice == 1 {
            82
        } else if choice == 2 {
            66
        } else {
            78
        }
    if side == "white" { white_byte } else { white_byte + 32 }
}

promo_letter : U64 -> Str
promo_letter = |choice|
    if choice == 0 {
        "Q"
    } else if choice == 1 {
        "R"
    } else if choice == 2 {
        "B"
    } else {
        "N"
    }

## The human side when exactly one seat is held (the arcade game
## against the AI), or "" for two humans / no humans.
human_side : Model -> Str
human_side = |model|
    if model.white.pid != 0 and model.black.pid == 0 {
        "white"
    } else if model.black.pid != 0 and model.white.pid == 0 {
        "black"
    } else {
        ""
    }

## Points for a human move against the AI: a tenth of the captured
## material, promotion value, and 25 for giving check. The win bonus
## itself is paid in `finish`.
move_award : Model, Model, Move -> U64
move_award = |before, after, move|
    if human_side(before) != before.turn {
        0
    } else {
        piece = cell_at(before.board, move.from)
        landed = cell_at(before.board, move.to)
        capture_value =
            if is_pawn(piece) and before.ep < 64 and move.to == before.ep and landed == empty_cell and (move.to % 8) != (move.from % 8) {
                100
            } else {
                piece_value(landed)
            }
        promo_points = if move.promo != 0 { (piece_value(move.promo) - 100) / 10 } else { 0 }
        check_points = if in_check(after.board, enemy_of(before.turn)) { 25 } else { 0 }
        capture_value / 10 + promo_points + check_points
    }

## A game ends: pay the win bonus and move the ladder. Beating the
## AI raises the level for the next game (cap 3); losing to it eases
## the level down (floor 1); a draw pays 100 and holds the level.
## Two-human games keep level and score untouched.
finish : Model, Str, Str -> Model
finish = |model, phase, winner| {
    human = human_side(model)
    if human == "" {
        { ..model, phase: phase, winner: winner }
    } else if phase == "draw" {
        { ..model, phase: phase, winner: winner, score: model.score + 100, note: "draw +100 - [New] for another" }
    } else if winner == human {
        raised = if model.level < 3 { model.level + 1 } else { 3 }
        { ..model, phase: phase, winner: winner, score: model.score + 250 * model.level, level: raised, note: "win +${(250 * model.level).to_str()} - level ${raised.to_str()} next" }
    } else {
        eased = if model.level > 1 { model.level - 1 } else { 1 }
        { ..model, phase: phase, winner: winner, level: eased, note: "AI wins - level ${eased.to_str()} next, [New]" }
    }
}

## A player's move is on the board and the turn passes. The position
## before the move becomes the undo checkpoint. If the side now to
## move is mated, the mover wins; if stalemated, drawn. If that side
## has no player, the AI replies at once.
complete_turn : Model, Model, Move -> Model
complete_turn = |before, model, move| {
    mover = model.turn
    checkpoint =
        if seat_of(before, mover).pid != 0 {
            {
                ..model,
                has_prev: 1,
                prev_board: before.board,
                prev_castling: before.castling,
                prev_ep: before.ep,
                prev_plies: before.plies,
                prev_rng: before.rng,
                prev_score: before.score,
                prev_turn: before.turn,
            }
        } else {
            model
        }
    passed = {
        ..checkpoint,
        turn: enemy_of(mover),
        note: "",
        resign_arm: 0,
        last: "${mover} ${move_name(move)}",
        score: model.score + move_award(before, model, move),
    }
    status = position_status(model_pos(passed), passed.turn)
    if status == "checkmate" {
        finish(passed, "checkmate", mover)
    } else if status == "stalemate" or status == "draw" {
        # "draw" is insufficient material; both pay out via finish.
        finish(passed, "draw", "")
    } else if seat_of(passed, passed.turn).pid == 0 {
        ai_turn(passed)
    } else {
        passed
    }
}

## The AI moves for the side to move, at the model's level.
ai_turn : Model -> Model
ai_turn = |model| {
    side = model.turn
    if List.is_empty(legal_moves(model_pos(model), side)) {
        model
    } else {
        choice = ai_choose(model_pos(model), model.rng, side, model.level)
        after = apply_move(model_pos(model), choice.move)
        last = if model.last == "" { "AI ${move_name(choice.move)}" } else { "${model.last}  AI ${move_name(choice.move)}" }
        settled = { ..model, board: after.board, castling: after.castling, ep: after.ep, rng: choice.rng, plies: model.plies + 1, turn: enemy_of(side), selected: 0, promo: 0, resign_arm: 0, last: last }
        status = position_status(model_pos(settled), settled.turn)
        if status == "checkmate" {
            finish(settled, "checkmate", side)
        } else if status == "stalemate" or status == "draw" {
            finish(settled, "draw", "")
        } else {
            settled
        }
    }
}

## When the side to move has no player but the other side has one, the
## AI moves now (after a leave, or opening a restarted game).
ai_fill : Model -> Model
ai_fill = |model|
    if model.phase == "playing" and seat_of(model, model.turn).pid == 0 and seat_of(model, enemy_of(model.turn)).pid != 0 {
        ai_turn(model)
    } else {
        model
    }

# --- the weak AI ---------------------------------------------------------------

piece_value : U8 -> U64
piece_value = |cell|
    if cell == 80 or cell == 112 {
        100
    } else if cell == 78 or cell == 110 or cell == 66 or cell == 98 {
        300
    } else if cell == 82 or cell == 114 {
        500
    } else if cell == 81 or cell == 113 {
        900
    } else {
        0
    }

## One ply of greed, nothing more: the material captured by this
## move (an en-passant victim counts, though it does not sit on the
## landing square), the promotion bonus, and a whisper for advancing
## a pawn. Whether the moved piece hangs, whether the move opens a
## line, what the opponent threatens — none of it is considered.
score_move : Pos, Move -> U64
score_move = |pos, move| {
    piece = cell_at(pos.board, move.from)
    landed_cell = cell_at(pos.board, move.to)
    captured_value =
        if is_pawn(piece) and pos.ep < 64 and move.to == pos.ep and landed_cell == empty_cell and (move.to % 8) != (move.from % 8) {
            100
        } else {
            piece_value(landed_cell)
        }
    promo_bonus = if move.promo != 0 { piece_value(move.promo) - 100 } else { 0 }
    advance = if piece == 112 { (move.to / 8) * 2 } else if piece == 80 { (7 - move.to / 8) * 2 } else { 0 }
    captured_value + promo_bonus + advance
}

## Material on the board for a side, in centipawns (king excluded).
material : Str, Str -> U64
material = |board, side|
    List.fold(Str.to_utf8(board), 0, |acc, cell|
        if side_of(cell) == side {
            acc + piece_value(cell)
        } else {
            acc
        })

material_diff_text : Str -> Str
material_diff_text = |board| {
    white = material(board, "white")
    black = material(board, "black")
    if white >= black {
        "+${((white - black) / 100).to_str()}"
    } else {
        "-${((black - white) / 100).to_str()}"
    }
}

## Level-aware move score. Level 1 is the original one-ply greed.
## Level 2 halves the opponent's best reply capture against the
## gain; level 3 subtracts it in full, pays for check and mate, and
## avoids stalemating a won position. Offset by 10000 so the U64
## score never underflows.
score_move_level : Pos, Move, U64, Str -> U64
score_move_level = |pos, move, level, side|
    if level <= 1 {
        score_move(pos, move)
    } else {
        after = apply_move(pos, move)
        enemy = enemy_of(side)
        replies = legal_moves(after, enemy)
        best_reply = List.fold(replies, 0, |acc, reply|
            if score_move(after, reply) > acc {
                score_move(after, reply)
            } else {
                acc
            })
        penalty = if level == 2 { best_reply / 2 } else { best_reply }
        check_bonus = if in_check(after.board, enemy) { if level == 2 { 50 } else { 150 } } else { 0 }
        mate_bonus = if List.is_empty(replies) and in_check(after.board, enemy) { 5000 } else { 0 }
        stale_penalty = if List.is_empty(replies) and !in_check(after.board, enemy) { 400 } else { 0 }
        10000 + score_move(pos, move) + check_bonus + mate_bonus - penalty - stale_penalty
    }

## Pick a move for `side` at a level. Level 1: one draw in four is a
## uniformly random legal move, jitter 0..40. Level 2: one in ten,
## jitter 0..15, reply-aware at half weight. Level 3: no blunder
## draw, jitter 0..5, full reply awareness.
ai_choose : Pos, U64, Str, U64 -> { move : Move, rng : U64 }
ai_choose = |pos, rng, side, level| {
    moves = legal_moves(pos, side)
    fallback = { from: 0, to: 0, promo: 0 }
    first_move = match List.first(moves) {
        Ok(move) => move
        Err(_) => fallback
    }
    rng_drawn = xorshift(rng)
    if List.is_empty(moves) {
        { move: fallback, rng: rng_drawn }
    } else if (level == 1 and rng_drawn % 4 == 0) or (level == 2 and rng_drawn % 10 == 0) {
        chosen_move = match List.get(moves, (rng_drawn / 4) % List.len(moves)) {
            Ok(move) => move
            Err(_) => first_move
        }
        { move: chosen_move, rng: rng_drawn }
    } else {
        scored = List.fold(
            moves,
            { rng: rng_drawn, best: first_move, best_score: 0, seen: 0 },
            |acc, move| {
                drawn = xorshift(acc.rng)
                score = score_move_level(pos, move, level, side) + (drawn % (if level == 1 { 41 } else if level == 2 { 16 } else { 6 }))
                if acc.seen == 0 or score > acc.best_score {
                    { rng: drawn, best: move, best_score: score, seen: acc.seen + 1 }
                } else {
                    { rng: drawn, best: acc.best, best_score: acc.best_score, seen: acc.seen + 1 }
                }
            },
        )
        { move: scored.best, rng: scored.rng }
    }
}

## xorshift64: shifts and xors only, so no arithmetic can overflow.
## (The pinned compiler puts these on the concrete type: U64.bitwise_xor,
## U64.shl_wrap, U64.shr_zf_wrap — there is no Num.bitwise_xor.)
xorshift : U64 -> U64
xorshift = |state| {
    a = U64.bitwise_xor(state, U64.shl_wrap(state, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

# --- rendering ---------------------------------------------------------------

frame_width : U64
frame_width = 44

frame_height : U64
frame_height = 16

## Button rows declared in the view text; the shared
## default-controls deck parses these bracketed labels, and each
## label canonicalises to the same logged key as the keyboard.
nav_buttons : Str
nav_buttons = "[Up] [Down] [Left] [Right] [Select]"

core_buttons : Str
core_buttons = "[Hint] [Undo] [Resign] [Level] [New]"

promo_buttons : Str
promo_buttons = "[Prev] [Next] [Select] promote" 

plain : { fg : U8, bg : U8, bold : Bool }
plain = { fg: 0, bg: 0, bold: Bool.False }

view : Model -> Str
view = |model| Screen.render_json(frame(model))

## Sessions with a viewport render through `layout`; the game renders
## at its declared dimensions and the host crops, so every mode and
## viewport sees the same frame.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

frame : Model -> Screen
frame = |model| {
    hud = "CHESS LV${model.level.to_str()} ${level_name(model.level)} SCORE ${model.score.to_str()} MAT ${material_diff_text(model.board)} MOVE ${(model.plies / 2 + 1).to_str()}"
    base = Screen.put_text(Screen.new(frame_width, frame_height), 0, 0, hud, plain)
    header = Screen.put_text(base, 0, 1, "   a  b  c  d  e  f  g  h", plain)
    ranked = List.fold([0, 1, 2, 3, 4, 5, 6, 7], header, |screen, row|
        Screen.put_text(screen, 0, 2 + row, (8 - row).to_str(), plain))
    cells = List.fold(
        List.map_with_index(Str.to_utf8(model.board), |cell, index| { cell: cell, index: index }),
        ranked,
        |screen, entry|
            Screen.put_text(screen, 2 + (entry.index % 8) * 3, 2 + entry.index / 8, glyph_for(entry.cell, entry.index), style_for(entry.cell)),
    )
    marked = if model.selected == 1 { mark(cells, model.sel, 46) } else { cells }
    cursored = mark(marked, model.cursor, 226)
    status = Screen.put_text(cursored, 0, 10, status_text(model), plain)
    feedback =
        if model.note != "" {
            model.note
        } else if model.last != "" {
            "last: ${model.last}"
        } else {
            "GOAL: checkmate the AI to level up"
        }
    noted = Screen.put_text(status, 0, 11, feedback, plain)
    seated = Screen.put_text(noted, 0, 12, "W:${short(seat_label(model.white))}  B:${short(seat_label(model.black))}", plain)
    nav = Screen.put_text(seated, 0, 13, nav_buttons, plain)
    core = Screen.put_text(nav, 0, 14, core_buttons, plain)
    footer = if model.promo == 1 { "${promo_buttons} ${promo_letter(model.promo_choice)}" } else { help_text(model) }
    Screen.put_text(core, 0, 15, footer, plain)
}

## Who plays a side: the seated player's name, or the AI.
seat_label : Seat -> Str
seat_label = |seat| if seat.pid == 0 { "AI" } else { seat.name }

short : Str -> Str
short = |text| Screen.fit(text, 9).text

## Uppercase letters are white (the human), lowercase are black (the
## AI). A dot marks an empty dark square.
glyph_for : U8, U64 -> Str
glyph_for = |cell, index|
    if cell == 75 {
        " K "
    } else if cell == 81 {
        " Q "
    } else if cell == 82 {
        " R "
    } else if cell == 66 {
        " B "
    } else if cell == 78 {
        " N "
    } else if cell == 80 {
        " P "
    } else if cell == 107 {
        " k "
    } else if cell == 113 {
        " q "
    } else if cell == 114 {
        " r "
    } else if cell == 98 {
        " b "
    } else if cell == 110 {
        " n "
    } else if cell == 112 {
        " p "
    } else if (index / 8 + index % 8) % 2 == 1 {
        " . "
    } else {
        "   "
    }

style_for : U8 -> { fg : U8, bg : U8, bold : Bool }
style_for = |cell|
    if is_white(cell) {
        { fg: 231, bg: 0, bold: Bool.True }
    } else if is_black(cell) {
        { fg: 245, bg: 0, bold: Bool.False }
    } else {
        plain
    }

## Bracket a square: green for the selected piece, yellow for the
## cursor (drawn last, so the cursor wins when they coincide).
mark : Screen, U64, U8 -> Screen
mark = |screen, index, color| {
    style = { fg: color, bg: 0, bold: Bool.True }
    row = index / 8
    col = index % 8
    Screen.put_text(Screen.put_text(screen, 2 + col * 3, 2 + row, "[", style), 4 + col * 3, 2 + row, "]", style)
}

status_text : Model -> Str
status_text = |model| {
    versus = model.white.pid != 0 and model.black.pid != 0
    black_solo = model.black.pid != 0 and model.white.pid == 0
    if model.phase == "checkmate" and model.winner == "white" {
        if versus { "WHITE WINS BY CHECKMATE!" } else if black_solo { "CHECKMATE - AI WINS" } else { "YOU WIN BY CHECKMATE!" }
    } else if model.phase == "checkmate" and model.winner == "black" {
        if versus { "BLACK WINS BY CHECKMATE!" } else if black_solo { "YOU WIN BY CHECKMATE!" } else { "CHECKMATE - AI WINS" }
    } else if model.phase == "resigned" and model.winner == "white" {
        "BLACK RESIGNED - WHITE WINS"
    } else if model.phase == "resigned" {
        "WHITE RESIGNED - BLACK WINS"
    } else if model.phase == "draw" {
        "DRAW"
    } else if model.promo == 1 {
        "PROMOTE: ${promo_letter(model.promo_choice)} ([Prev] [Next] [Select])"
    } else if in_check(model.board, model.turn) and model.selected == 1 {
        "CHECK! pick a landing that answers it"
    } else if in_check(model.board, model.turn) {
        "CHECK! ${model.turn} must answer it"
    } else if model.selected == 1 {
        "selected ${square_name(model.sel)}: pick a landing"
    } else if versus or black_solo {
        if in_check(model.board, model.turn) { "CHECK - ${model.turn} to play" } else { "${model.turn} to play" }
    } else if in_check(model.board, model.turn) {
        "CHECK - your move"
    } else {
        "your move: white to play"
    }
}

help_text : Model -> Str
help_text = |model|
    if model.phase == "playing" {
        "keys: arrows/WASD H U X L R, or e2e4"
    } else {
        "[New] another game  [Undo] take back"
    }

# --- records, wants, snapshot --------------------------------------------------

result_outcome : Model -> Str
result_outcome = |model|
    if (model.phase == "checkmate" or model.phase == "resigned") and model.winner == "white" {
        "white_wins"
    } else if (model.phase == "checkmate" or model.phase == "resigned") and model.winner == "black" {
        "black_wins"
    } else if model.phase == "draw" {
        "draw"
    } else {
        "in_progress"
    }

result_summary : Model -> Str
result_summary = |model|
    if model.phase == "checkmate" and model.winner == "white" {
        "White wins by checkmate in ${model.plies.to_str()} plies"
    } else if model.phase == "checkmate" and model.winner == "black" {
        "Black wins by checkmate in ${model.plies.to_str()} plies"
    } else if model.phase == "resigned" and model.winner == "white" {
        "Black resigns; white wins in ${model.plies.to_str()} plies"
    } else if model.phase == "resigned" {
        "White resigns; black wins in ${model.plies.to_str()} plies"
    } else if model.phase == "draw" {
        "Draw by stalemate in ${model.plies.to_str()} plies"
    } else {
        "Chess in progress (${model.plies.to_str()} plies, ${model.turn} to move)"
    }

# Board indexes a touch host may highlight. Start squares can repeat for
# pieces with several legal moves. After selection show only next landings.
tap_choices : Model -> List(U64)
tap_choices = |model|
    if model.phase != "playing" or model.promo == 1 {
        []
    } else {
        moves = legal_moves(model_pos(model), model.turn)
        if model.selected == 1 {
            List.map(List.keep_if(moves, |m| m.from == model.sel), |m| m.to)
        } else {
            List.map(moves, |m| m.from)
        }
    }

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |model| encode_or_crash(
    RocJson.Object([
        { key: "choices", value: RocJson.Array(List.map(tap_choices(model), |i| RocJson.Number(i.to_str()))) },
        { key: "check", value: RocJson.Bool(in_check(model.board, model.turn)) },
        { key: "white", value: RocJson.Number(count_side(model.board, "white").to_str()) },
        { key: "black", value: RocJson.Number(count_side(model.board, "black").to_str()) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "plies", value: RocJson.Number(model.plies.to_str()) },
        { key: "turn", value: RocJson.String(model.turn) },
        { key: "board", value: RocJson.String(model.board) },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "last_move", value: RocJson.String(model.last) },
        { key: "material_white", value: RocJson.Number(material(model.board, "white").to_str()) },
        { key: "material_black", value: RocJson.Number(material(model.board, "black").to_str()) },
        { key: "white_player", value: RocJson.String(seat_label(model.white)) },
        { key: "black_player", value: RocJson.String(seat_label(model.black)) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("chess") },
                { key: "result_kind", value: RocJson.String("match") },
                { key: "players", value: RocJson.Array([RocJson.String(seat_label(model.white)), RocJson.String(seat_label(model.black))]) },
                { key: "outcome", value: RocJson.String(result_outcome(model)) },
                { key: "summary", value: RocJson.String(result_summary(model)) },
            ]),
        },
    ]),
)

## Turn-based with no tick or requests. Ordinary sessions subscribe to
## `players` so seats show names and a player who leaves opens their
## seat to the AI. Moves arrive as participant input events.
wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model|
    if model.local_only {
        "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    } else {
        "{\"v\":1,\"subscribe\":[\"players\"],\"requests\":[]}"
    }

## The whole model as one JSON object; `restore` reads it back with
## per-field defaults, so a checkpoint the game cannot parse restarts
## the opening position rather than trapping.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |model| {
    fields = [
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "winner", value: RocJson.String(model.winner) },
        { key: "board", value: RocJson.String(model.board) },
        { key: "cursor", value: RocJson.Number(model.cursor.to_str()) },
        { key: "selected", value: RocJson.Number(model.selected.to_str()) },
        { key: "sel", value: RocJson.Number(model.sel.to_str()) },
        { key: "promo", value: RocJson.Number(model.promo.to_str()) },
        { key: "promo_choice", value: RocJson.Number(model.promo_choice.to_str()) },
        { key: "castling", value: RocJson.Number(model.castling.to_str()) },
        { key: "ep", value: RocJson.Number(model.ep.to_str()) },
        { key: "rng", value: RocJson.Number(model.rng.to_str()) },
        { key: "plies", value: RocJson.Number(model.plies.to_str()) },
        { key: "turn", value: RocJson.String(model.turn) },
        { key: "white_pid", value: RocJson.Number(model.white.pid.to_str()) },
        { key: "white_name", value: RocJson.String(model.white.name) },
        { key: "black_pid", value: RocJson.Number(model.black.pid.to_str()) },
        { key: "black_name", value: RocJson.String(model.black.name) },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "last", value: RocJson.String(model.last) },
        { key: "has_prev", value: RocJson.Number(model.has_prev.to_str()) },
        { key: "prev_board", value: RocJson.String(model.prev_board) },
        { key: "prev_castling", value: RocJson.Number(model.prev_castling.to_str()) },
        { key: "prev_ep", value: RocJson.Number(model.prev_ep.to_str()) },
        { key: "prev_plies", value: RocJson.Number(model.prev_plies.to_str()) },
        { key: "prev_rng", value: RocJson.Number(model.prev_rng.to_str()) },
        { key: "prev_score", value: RocJson.Number(model.prev_score.to_str()) },
        { key: "prev_turn", value: RocJson.String(model.prev_turn) },
        { key: "resign_arm", value: RocJson.Number(model.resign_arm.to_str()) },
    ]
    saved = if model.local_only {
        List.append(fields, { key: "local_only", value: RocJson.Number("1") })
    } else {
        fields
    }
    encode_or_crash(RocJson.Object(saved))
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text|
    match RocJson.decode(text) {
        Err(_) => init(0)
        Ok(event) => {
            fresh = init(0)
            raw_phase = string_field(event, "phase")
            raw_winner = string_field(event, "winner")
            turn = if string_field(event, "turn") == "black" { "black" } else { "white" }
            phase =
                if raw_phase == "checkmate" or raw_phase == "won" or raw_phase == "lost" {
                    "checkmate"
                } else if raw_phase == "resigned" {
                    "resigned"
                } else if raw_phase == "draw" {
                    "draw"
                } else {
                    "playing"
                }
            winner =
                if phase != "checkmate" and phase != "resigned" {
                    ""
                } else if raw_winner == "white" or raw_winner == "black" {
                    raw_winner
                } else if raw_phase == "won" {
                    "white"
                } else if raw_phase == "lost" {
                    "black"
                } else {
                    enemy_of(turn)
                }
            {
                local_only: num_field(event, "local_only", 0) == 1,
                phase: phase,
                winner: winner,
                board: board_field(event),
                cursor: clamp(num_field(event, "cursor", fresh.cursor), 0, 63),
                selected: if num_field(event, "selected", fresh.selected) == 1 { 1 } else { 0 },
                sel: clamp(num_field(event, "sel", fresh.sel), 0, 63),
                promo: if num_field(event, "promo", fresh.promo) == 1 { 1 } else { 0 },
                promo_choice: clamp(num_field(event, "promo_choice", fresh.promo_choice), 0, 3),
                castling: clamp(num_field(event, "castling", fresh.castling), 0, 15),
                ep: clamp(num_field(event, "ep", fresh.ep), 0, 64),
                rng: num_field(event, "rng", fresh.rng),
                plies: num_field(event, "plies", fresh.plies),
                turn: turn,
                white: restored_seat(event, "white_pid", "white_name"),
                black: restored_seat(event, "black_pid", "black_name"),
                roster: [],
                note: "",
                level: clamp(num_field(event, "level", fresh.level), 1, 3),
                score: num_field(event, "score", fresh.score),
                last: sanitize(string_field(event, "last")),
                has_prev: if num_field(event, "has_prev", fresh.has_prev) == 1 { 1 } else { 0 },
                prev_board: board_field_key(event, "prev_board"),
                prev_castling: clamp(num_field(event, "prev_castling", fresh.prev_castling), 0, 15),
                prev_ep: clamp(num_field(event, "prev_ep", fresh.prev_ep), 0, 64),
                prev_plies: num_field(event, "prev_plies", fresh.prev_plies),
                prev_rng: num_field(event, "prev_rng", fresh.prev_rng),
                prev_score: num_field(event, "prev_score", fresh.prev_score),
                prev_turn: if string_field(event, "prev_turn") == "black" { "black" } else { "white" },
                resign_arm: if num_field(event, "resign_arm", fresh.resign_arm) == 1 { 1 } else { 0 },
                refused_caps: [],
                difficulty: "normal",
            }
        }
    }

## A restored board must be exactly 64 cells of piece bytes; anything
## else falls back to the opening position.
board_field = |event| board_field_key(event, "board")

board_field_key = |event, key| {
    text = string_field(event, key)
    bytes = Str.to_utf8(text)
    valid = List.fold(bytes, Bool.True, |acc, byte|
        acc and (byte == empty_cell or is_white(byte) or is_black(byte)))
    if List.len(bytes) == 64 and valid {
        match Str.from_utf8(bytes) {
            Ok(clean) => clean
            Err(_) => start_board
        }
    } else {
        start_board
    }
}

## A restored seat keeps its participant and a sanitized name; an open
## seat stays open whatever name the text carries.
restored_seat = |event, pid_key, name_key| {
    pid = num_field(event, pid_key, 0)
    if pid == 0 { open_seat } else { { pid: pid, name: sanitize(string_field(event, name_key)) } }
}

## Preserve valid UTF-8 names while stripping control characters (including ESC)
## and capping to 64 Unicode scalar values without splitting multi-byte chars.
sanitize : Str -> Str
sanitize = |name| {
    filtered = List.keep_if(Str.to_utf8(name), |b| b >= 32 and b != 127 and b != 34)
    match Str.from_utf8(filtered) {
        Ok(text) => Screen.fit(text, 64).text
        Err(_) => ""
    }
}

## Clamp a restored scalar into the range the game can render and
## step without underflowing; snapshots are self-produced, but
## `restore` stays total on hostile text too.
clamp : U64, U64, U64 -> U64
clamp = |value, low, high|
    if value < low {
        low
    } else if value > high {
        high
    } else {
        value
    }

# --- JSON helpers --------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "chess attempted to encode an invalid or oversized JSON value"
}

field = |value, key| match RocJson.get(value, key) {
    Ok(found) => found
    Err(_) => RocJson.Null
}

string_field = |value, key| match RocJson.as_string(field(value, key)) {
    Ok(text) => text
    Err(_) => ""
}

num_value = |value| match RocJson.as_number(value) {
    Ok(text) =>
        match U64.from_str(text) {
            Ok(number) => number
            Err(_) => 0
        }

    Err(_) => 0
}

num_field = |value, key, fallback|
    match RocJson.get(value, key) {
        Ok(found) =>
            match RocJson.as_number(found) {
                Ok(_) => num_value(found)
                Err(_) => fallback
            }

        Err(_) => fallback
    }

# --- tests ---------------------------------------------------------------------
#
# (The pinned compiler takes single-expression expects in app files —
# no block form — so scenarios are named defs and the expects assert
# over them.)

first_or_empty : List(Move) -> Move
first_or_empty = |moves|
    match List.first(moves) {
        Ok(move) => move
        Err(_) => { from: 0, to: 0, promo: 0 }
    }

## Play the named move if it is legal in the position; an illegal
## "move" returns the position unchanged, so the expects below fail
## loudly if a line they rely on is not actually playable.
play : Pos, Str, U64, U64, U8 -> Pos
play = |pos, side, from, to, promo| {
    found = List.keep_if(legal_moves(pos, side), |move| move.from == from and move.to == to and move.promo == promo)
    match List.first(found) {
        Ok(move) => apply_move(pos, move)
        Err(_) => pos
    }
}

expect Str.count_utf8_bytes(start_board) == 64
expect count_side(start_board, "white") == 16 and count_side(start_board, "black") == 16
expect init(0).phase == "playing" and init(0).cursor == 52

# The opening position gives each side the standard twenty moves,
# and a double push sets the en-passant target on the skipped square.
expect List.len(legal_moves(start_pos, "white")) == 20
expect List.len(legal_moves(start_pos, "black")) == 20
expect play(start_pos, "white", 52, 36, 0).ep == 44
expect cell_at(play(start_pos, "white", 52, 36, 0).board, 36) == 80

# Cursor movement clamps at the board edges.
expect apply_key(init(0), Up).cursor == 44
expect apply_key(init(0), Down).cursor == 60

# A host tick is not a subscription this game holds; it changes nothing.
expect update(init(0), 0, "{\"cap\":\"time.tick\",\"interval\":1000,\"now\":1}") == init(0)

# --- scholar's mate: a forced mate line -----------------------------------------

mate1 = play(start_pos, "white", 52, 36, 0)
mate2 = play(mate1, "black", 12, 28, 0)
mate3 = play(mate2, "white", 61, 34, 0)
mate4 = play(mate3, "black", 1, 18, 0)
mate5 = play(mate4, "white", 59, 31, 0)
mate6 = play(mate5, "black", 6, 21, 0)
mate7 = play(mate6, "white", 31, 13, 0)

expect position_status(mate6, "white") == "playing"
expect in_check(mate7.board, "black") and position_status(mate7, "black") == "checkmate"
expect count_side(mate7.board, "black") == 15

# --- castling ---------------------------------------------------------------------

castle_board = board_from_rows([
    "....k...",
    "........",
    "........",
    "........",
    "........",
    "........",
    "........",
    "R...K..R",
])

castle_pos = { board: castle_board, castling: 15, ep: 64 }
castle_moves_white = legal_moves(castle_pos, "white")

expect List.any(castle_moves_white, |move| move.from == 60 and move.to == 62)
expect List.any(castle_moves_white, |move| move.from == 60 and move.to == 58)

castled = play(castle_pos, "white", 60, 62, 0)

expect cell_at(castled.board, 62) == 75 and cell_at(castled.board, 61) == 82
expect cell_at(castled.board, 60) == empty_cell and cell_at(castled.board, 63) == empty_cell
expect castled.castling == 12

# A rook on the f-file covers f1, so kingside castling — which must
# cross f1 — is illegal, while queenside castling stays legal.
castle_threat_board = board_from_rows([
    "....kr..",
    "........",
    "........",
    "........",
    "........",
    "........",
    "........",
    "R...K..R",
])

castle_threat_moves = legal_moves({ board: castle_threat_board, castling: 15, ep: 64 }, "white")

expect !List.any(castle_threat_moves, |move| move.from == 60 and move.to == 62)
expect List.any(castle_threat_moves, |move| move.from == 60 and move.to == 58)

# --- en passant ---------------------------------------------------------------------

ep_board = board_from_rows([
    "....k...",
    "........",
    "........",
    "...pP...",
    "........",
    "........",
    "........",
    "....K...",
])

ep_pos = { board: ep_board, castling: 0, ep: 19 }

expect List.any(legal_moves(ep_pos, "white"), |move| move.from == 28 and move.to == 19)

ep_after = play(ep_pos, "white", 28, 19, 0)

expect cell_at(ep_after.board, 19) == 80
expect cell_at(ep_after.board, 27) == empty_cell and cell_at(ep_after.board, 28) == empty_cell
expect ep_after.ep == 64

# --- promotion ------------------------------------------------------------------------

promo_board = board_from_rows([
    "....k...",
    "P.......",
    "........",
    "........",
    "........",
    "........",
    "........",
    "....K...",
])

promo_pos = { board: promo_board, castling: 0, ep: 64 }
promo_from_a7 = List.keep_if(legal_moves(promo_pos, "white"), |move| move.from == 8)

# The push to a8 expands into exactly the four promotion choices.
expect List.len(promo_from_a7) == 4
expect cell_at(play(promo_pos, "white", 8, 0, 81).board, 0) == 81
expect cell_at(play(promo_pos, "white", 8, 0, 78).board, 0) == 78

# The same promotion driven through the cursor: confirming the
# landing opens the choice, Right cycles queen to rook, Enter plays
# it, and the AI answers (its king must flee the new rook's rank).
promo_start = { ..init(1), board: board_from_rows(["....k..p", "P.......", "........", "........", "........", "........", "........", "....K..."]), cursor: 0, selected: 1, sel: 8, castling: 0, ep: 64 }
promo_open = confirm(promo_start)
promo_cycled = apply_key(promo_open, Right)
promo_done = apply_key(promo_cycled, Enter)

expect promo_open.promo == 1 and promo_cycled.promo_choice == 1
expect cell_at(promo_done.board, 0) == 82 and promo_done.phase == "playing" and promo_done.plies == 2

# --- stalemate --------------------------------------------------------------------------

stale_board = board_from_rows([
    "k.......",
    "........",
    ".Q......",
    "........",
    "........",
    "........",
    "........",
    "....K...",
])

stale_pos = { board: stale_board, castling: 0, ep: 64 }

expect !in_check(stale_pos.board, "black")
expect position_status(stale_pos, "black") == "stalemate"

# --- pins ---------------------------------------------------------------------------------

pin_board = board_from_rows([
    "k...r...",
    "........",
    "........",
    "........",
    "........",
    "........",
    "....N...",
    "....K...",
])

pin_pos = { board: pin_board, castling: 0, ep: 64 }

# The knight on e2 shields its king from the rook on e8: every
# knight move would expose check, so it has no legal move at all.
expect List.is_empty(List.keep_if(legal_moves(pin_pos, "white"), |move| move.from == 52))

# --- the weak AI ----------------------------------------------------------------------------

ai_board = board_from_rows([
    "....k...",
    "........",
    "........",
    "...p....",
    "....Q...",
    "........",
    "........",
    "....K...",
])

ai_pos = { board: ai_board, castling: 0, ep: 64 }

# One ply of greed: capturing the queen dwarfs any quiet push.
expect score_move(ai_pos, { from: 27, to: 36, promo: 0 }) > score_move(ai_pos, { from: 27, to: 35, promo: 0 }) + 100

ai_open = ai_choose(start_pos, 7, "black", 1)

# Whatever the jitter or the blunder draw picks, it is a legal move.
expect List.any(legal_moves(start_pos, "black"), |move| move == ai_open.move)

# --- a full opening move through the keys ------------------------------------------------------

picked = apply_key(init(0), Enter)
opened = List.fold([Enter, Up, Up, Enter], init(0), apply_key)

expect picked.selected == 1
expect confirm(picked).selected == 0
expect opened.plies == 2 and opened.phase == "playing"
expect cell_at(opened.board, 36) == 80 and cell_at(opened.board, 52) == empty_cell
expect count_side(opened.board, "white") == 16 and count_side(opened.board, "black") == 16

# --- snapshot round-trip --------------------------------------------------------------------------

mid_game = { ..init(12345), cursor: 36, ep: 44, plies: 1 }

expect restore(snapshot(mid_game)) == mid_game
expect restore("not json at all") == init(0)

# --- seats and turns (slice 3 of #14862) ----------------------------------------------
#
# Participant 7 joins as ann and 9 as bo. "x" is no control at all, so
# it seats a player without changing the board; " " confirms; w/a/s/d
# move the cursor, which starts on e2.

joined_event : U64, Str -> Str
joined_event = |pid, name| "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":${pid.to_str()},\"name\":\"${name}\"}}"

left_event : U64 -> Str
left_event = |pid| "{\"cap\":\"players\",\"event\":\"left\",\"participant\":{\"id\":${pid.to_str()},\"name\":\"x\"}}"

lobby = update(update(init(0), 0, joined_event(7, "ann")), 0, joined_event(9, "bo"))
white_seated = update(init(0), 0, joined_event(7, "ann"))
both_seated = lobby

expect List.len(lobby.roster) == 2 and lobby.white == { pid: 7, name: "ann" } and lobby.black == { pid: 9, name: "bo" }
expect white_seated.white == { pid: 7, name: "ann" } and white_seated.black.pid == 0
expect both_seated.black == { pid: 9, name: "bo" } and both_seated.board == start_board and both_seated.turn == "white"

# Out of turn, a watcher, the host and a forged presence event from a
# participant all change nothing.
expect update(both_seated, 9, " ") == both_seated
expect update(both_seated, 9, "w") == both_seated
expect update(both_seated, 11, " ww ") == both_seated
expect update(both_seated, 0, " ww ") == both_seated
expect update(both_seated, 9, left_event(7)) == both_seated

# White plays e2-e4; with black seated the AI does not reply, and the
# rest of white's event cannot move for black.
white_moved = update(both_seated, 7, " ww ")
white_moved_extra = update(both_seated, 7, " ww www ss ")

expect white_moved.turn == "black" and white_moved.plies == 1
expect cell_at(white_moved.board, 36) == 80 and cell_at(white_moved.board, 52) == empty_cell
expect white_moved_extra == white_moved
expect update(white_moved, 7, " ") == white_moved

# Black answers e7-e5 and the turn comes back to white.
black_moved = update(white_moved, 9, "www ss ")

expect black_moved.turn == "white" and black_moved.plies == 2
expect cell_at(black_moved.board, 28) == 112 and cell_at(black_moved.board, 12) == empty_cell

# A third participant still only watches once both seats are held.
expect update(black_moved, 11, "x") == black_moved

# Black leaves on white's move: the seat opens and the board says so;
# nothing moves until white does, then the AI answers for black.
black_gone = update(black_moved, 0, left_event(9))

expect black_gone.black == open_seat and black_gone.board == black_moved.board
expect black_gone.note == "black left: AI plays black" and List.len(black_gone.roster) == 1

# White leaves on white's move with black still seated: the AI moves
# for white at once and the turn passes to black.
white_gone = update(black_moved, 0, left_event(7))

expect white_gone.white == open_seat and white_gone.turn == "black" and white_gone.plies == 3

# A returning player takes the open seat on join.
white_back = update(white_gone, 0, joined_event(12, "cy"))

expect white_back.white == { pid: 12, name: "cy" } and white_back.turn == "black"

# One player alone gets the single-player game: the AI answers at once.
solo = update(update(init(0), 7, "x"), 7, " ww ")

expect solo.turn == "white" and solo.plies == 2 and solo.black.pid == 0

# A typed opening follows the same seat and reply rules as the cursor.
# A vacant black seat must reply before control returns to white.
solo_uci = update(init(0), 7, "e2e4")

expect solo_uci.plies == 2 and solo_uci.turn == "white" and solo_uci.black.pid == 0
expect records(solo_uci) == records(solo) and solo_uci.rng == solo.rng
expect records(update(both_seated, 7, "e2e4")) == records(white_moved)

# Two seated players: white's mate ends the game for both, and the
# board names the winner rather than "you".
versus_mate = confirm({ ..both_seated, board: mate6.board, castling: mate6.castling, ep: mate6.ep, selected: 1, sel: 31, cursor: 13 })

expect versus_mate.phase == "checkmate" and versus_mate.winner == "white" and versus_mate.turn == "black"
expect status_text(versus_mate) == "WHITE WINS BY CHECKMATE!"

# Fool's mate via UCI algebraic coordinates reaches checkmate with black_wins app_result.
fools_mate = update(update(update(update(both_seated, 7, "f2f3"), 9, "e7e5"), 7, "g2g4"), 9, "d8h4")

expect fools_mate.phase == "checkmate" and fools_mate.winner == "black" and fools_mate.plies == 4
expect Str.contains(records(fools_mate), "\"outcome\":\"black_wins\"")
expect Str.contains(records(fools_mate), "\"result_kind\":\"match\"")

# Illegal UCI move refused without mutating board, plies, or turn,
# but now says so instead of failing silently.
expect update(both_seated, 7, "e2e5").board == both_seated.board and update(both_seated, 7, "e2e5").plies == 0 and update(both_seated, 7, "e2e5").turn == "white"
expect Str.contains(update(both_seated, 7, "e2e5").note, "illegal")

# A black pawn promotes to black's own queen.
black_promo = confirm_promo({ ..both_seated, board: board_from_rows(["....k...", "........", "........", "........", "........", "........", "p.......", "....K..."]), castling: 0, ep: 64, turn: "black", selected: 1, sel: 48, cursor: 56, promo: 1 })

expect cell_at(black_promo.board, 56) == 113 and black_promo.turn == "white"

# Records name the side to move and who plays each side.
expect Str.contains(records(both_seated), "\"white_player\":\"ann\"") and Str.contains(records(both_seated), "\"black_player\":\"bo\"")
expect Str.contains(records(solo), "\"black_player\":\"AI\"")

# The board is a record too, so every participant can check it.
expect Str.contains(records(both_seated), "\"board\":\"${start_board}\"")

# Seats survive a snapshot; the roster is rebuilt from presence.
expect restore(snapshot(black_moved)) == { ..black_moved, roster: [] }
expect restore(snapshot({ ..both_seated, white: { pid: 7, name: "a\"b" } })).white == { pid: 7, name: "ab" }

# Oracle: legal opening squares from the known positions above.
expect List.any(tap_choices(picked), |i| i == 36) and List.any(tap_choices(picked), |i| i == 44)

# --- arcade loop: buttons, aliases, score, levels, undo, resign -----------------
#
# The view declares the navigation and core buttons for the shared
# default-controls deck; every alias canonicalises to its logged key,
# so alias and key produce the identical model.

expect Str.contains(nav_buttons, "[Up]") and Str.contains(nav_buttons, "[Select]")
expect Str.contains(core_buttons, "[Hint]") and Str.contains(core_buttons, "[Undo]") and Str.contains(core_buttons, "[Resign]") and Str.contains(core_buttons, "[Level]") and Str.contains(core_buttons, "[New]")
expect Str.contains(promo_buttons, "[Prev]") and Str.contains(promo_buttons, "[Next]")

expect update(both_seated, 7, "[Up]") == update(both_seated, 7, "w")
expect update(both_seated, 7, "down") == update(both_seated, 7, "s")
expect update(both_seated, 7, "[Left]") == update(both_seated, 7, "a")
expect update(both_seated, 7, "Right") == update(both_seated, 7, "d")
expect update(both_seated, 7, "[Select]") == update(both_seated, 7, " ")
expect update(both_seated, 7, "[Hint]") == update(both_seated, 7, "h")
expect update(both_seated, 7, "level") == update(both_seated, 7, "l")
expect update(both_seated, 7, "[New]") == update(both_seated, 7, "r")
expect update(both_seated, 7, "reset") == update(both_seated, 7, "r")

promo_alias_start = { ..both_seated, promo: 1, promo_choice: 0, selected: 1, sel: 8, cursor: 0 }

expect update(promo_alias_start, 7, "[Next]") == update(promo_alias_start, 7, "d")
expect update(promo_alias_start, 7, "prev") == update(promo_alias_start, 7, "a")

# Material and last-move feedback are on the record.
expect material(start_board, "white") == 3900 and material(start_board, "black") == 3900
expect material_diff_text(start_board) == "+0"
expect Str.contains(solo_uci.last, "white e2-e4") and Str.contains(solo_uci.last, "AI")
expect Str.contains(records(solo_uci), "\"level\":1") and Str.contains(records(solo_uci), "\"last_move\"")

# Illegal confirms explain themselves; confirming another own piece
# reselects it instead of doing nothing.
expect Str.contains(confirm({ ..init(0), cursor: 36 }).note, "pick one of")
expect Str.contains(confirm({ ..init(0), selected: 1, sel: 52, cursor: 35 }).note, "illegal landing")
expect confirm({ ..init(0), selected: 1, sel: 52, cursor: 53 }).sel == 53

# Check is announced, not just recorded.
check_board = board_from_rows(["....k...", "........", "........", "........", ".......q", "........", "P.......", "....K..."])

expect in_check(check_board, "white")
expect Str.contains(status_text({ ..init(0), board: check_board }), "CHECK!")

# Hint pre-selects a legal move, costs 10, and [Select] plays it
# (the AI then replies, so two plies land).
hinted = hint_press({ ..init(0), score: 50 })
hint_played = confirm(hinted)

expect hinted.selected == 1 and hinted.score == 40 and Str.contains(hinted.note, "hint")
expect List.any(legal_moves(start_pos, "white"), |move| move.from == hinted.sel and move.to == hinted.cursor)
expect hint_played.plies == 2 and hint_played.phase == "playing"

# Level cycles 1 -> 2 -> 3 -> 1 and names itself.
expect level_press(init(0)).level == 2 and level_press(level_press(init(0))).level == 3
expect level_press(level_press(level_press(init(0)))).level == 1

# Level 3 refuses a defended pawn that level-1 greed takes: the black
# queen can capture the pawn on e4, but the white rook on the same rank
# recaptures the queen. Stepping aside to c4 instead hangs nothing --
# the pawn attacks d5 and f5, not c4, and the rook's rank is blocked
# by its own pawn -- so White's best reply is only the pawn push.
hang_board = board_from_rows(["k.......", "........", "........", "........", "...qP..R", "........", "........", "K......."])
hang_pos = { board: hang_board, castling: 0, ep: 64 }

expect score_move(hang_pos, { from: 35, to: 36, promo: 0 }) > score_move(hang_pos, { from: 35, to: 34, promo: 0 })
expect score_move_level(hang_pos, { from: 35, to: 36, promo: 0 }, 3, "black") < score_move_level(hang_pos, { from: 35, to: 34, promo: 0 }, 3, "black")
expect List.any(legal_moves(start_pos, "black"), |move| move == ai_choose(start_pos, 7, "black", 3).move)

# Undo takes back the human move and the AI reply together.
solo_undone = update(solo_uci, 7, "[Undo]")

expect solo_undone.board == start_board and solo_undone.plies == 0 and solo_undone.turn == "white"
expect update(solo_uci, 7, "u") == solo_undone
expect Str.contains(undo_press(init(0)).note, "nothing to undo")

# Resign is two presses, any other key disarms it, and it is a
# terminal route with a winner, an outcome, and a way back.
resign_armed = update(solo_uci, 7, "x")
resign_disarmed = update(update(solo_uci, 7, "x"), 7, "w")
resigned = update(resign_armed, 7, "[Resign]")

expect resign_armed.phase == "playing" and resign_disarmed.resign_arm == 0
expect resigned.phase == "resigned" and resigned.winner == "black"
expect Str.contains(records(resigned), "\"outcome\":\"black_wins\"")
expect Str.contains(status_text(resigned), "RESIGNED")
expect update(resigned, 7, "[Undo]").phase == "playing"
expect update(resigned, 7, "[New]").board == start_board

# Route to a terminal outcome against the AI: scholar's-mate finish
# pays the win bonus, raises the level, and [New] keeps both.
solo_mate_start = { ..white_seated, board: mate6.board, castling: mate6.castling, ep: mate6.ep }
solo_mate = update(solo_mate_start, 7, "h5f7")
solo_next = update(solo_mate, 7, "[New]")

expect solo_mate.phase == "checkmate" and solo_mate.winner == "white"
expect solo_mate.level == 2 and solo_mate.score >= 250
expect solo_next.phase == "playing" and solo_next.board == start_board
expect solo_next.level == 2 and solo_next.score == solo_mate.score

# Capture points: a solo queen takes a pawn for 10 points (plus the
# AI reply landing before control returns).
capture_start = { ..white_seated, board: board_from_rows(["....k...", "........", "........", "...p....", "....Q...", "........", "........", "....K..."]), castling: 0, ep: 64 }
captured = update(capture_start, 7, "e4d5")

expect captured.score >= 10 and captured.turn == "white" and captured.plies == 2

# Snapshot round-trip carries the arcade state, and an old snapshot
# without the new fields restores at level 1 with no score.
arcade_state = { ..solo_mate, note: "", roster: [] }

expect restore(snapshot(arcade_state)) == arcade_state
expect restore("{\"board\":\"${start_board}\"}").level == 1 and restore("{\"board\":\"${start_board}\"}").score == 0
expect restore(snapshot(resigned)).phase == "resigned" and restore(snapshot(resigned)).winner == "black"

## Merge oracle: insufficient material is a draw (K vs K, K+N vs K).
expect position_status({ board: "....k...${Str.repeat(".", 48)}....K...", castling: 0, ep: 64 }, "white") == "draw"
expect insufficient_material("....k...${Str.repeat(".", 47)}...NK...") and !insufficient_material(start_board)

# The local preset ignores host traffic and survives both a new game and
# a save round trip. Legacy saves and ordinary seeds still receive players.
expect {
    online = init(18446744073709551614)
    offline = init(18446744073709551615)
    join = joined_event(7, "ann")
    wants(online) == "{\"v\":1,\"subscribe\":[\"players\"],\"requests\":[]}"
    and !(Str.contains(snapshot(online), "local_only"))
    and wants(restore(snapshot(online))) == wants(online)
    and List.len(update(online, 0, join).roster) == 1
    and wants(offline) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    and update(offline, 0, join) == offline
    and restore(snapshot(offline)) == offline
    and wants(restart(offline)) == wants(offline)
}

# The opening moves and seat assignments are the same as in a live game.
expect {
    offline = init(18446744073709551615)
    alone = update(offline, 1, "e2e4")
    seated = update(update(offline, 1, "[Up]"), 2, "[Up]")
    first = update(seated, 1, "e2e4")
    second = update(first, 2, "e7e5")
    loaded = restore(snapshot(second))
    alone.plies == 2 and alone.turn == "white" and alone.black.pid == 0
    and snapshot(restore(snapshot(alone))) == snapshot(alone)
    and first.turn == "black" and first.plies == 1
    and loaded.white.pid == 1 and loaded.black.pid == 2
    and loaded.plies == 2 and loaded.turn == "white" and loaded.board == black_moved.board
    and snapshot(loaded) == snapshot(second) and wants(loaded) == wants(offline)
    and update(loaded, 0, left_event(1)) == loaded
    and wants(update(loaded, 1, "[New]")) == wants(offline)
}

# OptionalCap runtime refusal degrades cleanly: refused cap is dropped from wants and app keeps working.
expect {
    base = init(1)
    refused = update(base, 1, "{\"cap\":\"subscription\",\"spec\":\"players\",\"ok\":false,\"error\":\"cap_denied\"}")
    after_help = update(refused, 1, "help")
    granted = update(refused, 1, "{\"cap\":\"subscription\",\"spec\":\"players\",\"ok\":true}")
    OptionalCap.is_refused(refused.refused_caps, "players")
        and !Str.contains(wants(refused), "players")
        and view(refused) != ""
        and view(after_help) != ""
        and !OptionalCap.is_refused(granted.refused_caps, "players")
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
