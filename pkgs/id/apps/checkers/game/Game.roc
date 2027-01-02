import lib.RocJson
import lib.Screen
import lib.Key
import lib.RocText
import primitives.OptionalCap
import primitives.Cohort

# Checkers, as a Roc world program (slice 1 of #14862).
#
# The human plays red (bottom, moving up) against a deliberately weak
# AI playing black. Full English-draughts rules: captures are forced,
# multi-jumps are single moves, a man that reaches the far row is
# crowned and the turn ends, and kings move and capture both ways. A
# side with no pieces or no legal move loses.
#
# The AI is weak on purpose (the issue's acceptance bar) at the
# default `easy` difficulty: it looks exactly one ply ahead, scores a
# move only by the material it captures this turn plus a small
# advance/crowning bonus, adds uniform jitter to every score, and one
# draw in four ignores the scores entirely and plays a uniformly
# random legal move. It never checks whether the piece it just moved
# can be recaptured. A beginner is hampered; a competent child beats
# it easily. No search, no opening book, no positional table beyond
# the advance bonus. The `easy`/`medium`/`hard` commands switch
# difficulty for the AI seat(s): `medium` drops the random-move draw
# and the jitter and scores the opponent's best one-ply reply (so a
# hanging piece counts against the move), and `hard` adds larger
# positional/crowning weights and looks one counter-move deeper.
# `hint` names a suggested legal move for the side to move, scored
# the same way, without moving anything. The live score in the frame
# and records is material (man 100, king 300) plus 100 per capture
# made this game.
#
# Everything is a pure function of (model, event): keystrokes are
# journaled like any other world input, the AI's randomness comes from
# a xorshift PRNG carried in the model, and the journal replays a game
# exactly. The AI replies inside the same `update` that completes the
# human's turn, so at rest it is always red to move.
#
# The frame is data: `view`/`layout` render a `Screen` and the shell
# paints it in whichever presentation mode the session negotiated
# (alternate, primary, or low-write text, #14936/#14937). The game
# never changes when the mode does.
#
# Controls: arrow keys or WASD move the cursor, Enter (or Space)
# selects a piece and confirms a landing square; selecting a piece
# with a jump mid-chain must keep jumping. Enter (or R) starts a new
# game after a win or a loss. Text commands are exactly the frame's
# state-aware `Buttons:` row (the same strings in the text box, the
# terminal and the default-controls deck): cursor letters, `enter`
# while it would do something, `hint` while hints remain,
# `easy`/`medium`/`hard` before the first ply (difficulty then
# locks, so it cannot be lowered to steal a win or raised to lower
# par at the end), `reset`, and `next` after the game ends. A move
# may also be typed as coordinates (two squares, e.g. from-square
# then landing-square). Junk, extra arguments and currently-invalid
# commands are a loud ERROR with no state change beyond the note;
# watchers and the side not to move stay silent, as before. There
# is no undo: the model keeps no move history.
#
# Arcade campaign layer: the frame carries GOAL/DANGER/SCORE/GRADE
# lines. Grade points are 1000 plus the campaign side's score margin
# (the seated side; red unless only black is seated) minus debt,
# scored S-F against par, which rises with level and is higher on
# easier difficulties. `hint` is capped at three per game and costs
# 50 grade points each, so the oracle is never free. `reset` before
# any ply keeps the setup and the seed (no seed-shopping); mid-game
# it forfeits (100 grade debt carried into the next game, level and
# difficulty ease, new seed). `next`/`reset` after a finish starts
# the next game on a fresh seed: a win at or above par raises the
# level and steps the difficulty up, a win below par holds, and a
# loss or draw eases both. A game still undecided after 200 plies
# is adjudicated on score (higher wins, equal draws), so king
# shuffles cannot stall forever.
#
# Two players over the id network (slice 3 of #14862): the world
# holds two seats, red and black. A participant's first key takes the
# first open seat, red before black; with both seats held, a third
# participant only watches. Turn order is the world's rule, not the
# screen's: keys from the side not to move, from a watcher, or from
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
    board : Str,
    cursor : U64,
    selected : U64,
    sel : U64,
    chain : U64,
    rng : U64,
    plies : U64,
    red_captures : U64,
    black_captures : U64,
    turn : Str,
    difficulty : Str,
    red : Seat,
    black : Seat,
    roster : List(Seat),
    note : Str,
    level : U64,
    games : U64,
    hints : U64,
    forfeits : U64,
    refused_caps : List(Str),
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

## One full move: the path of landing squares (one for a step or a
## single jump, more for a multi-jump chain) and the jumped pieces.
Move : { from : U64, landings : List(U64), captured : List(U64) }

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
# The board is a 64-byte string, row-major, row 0 at the top (black's
# home rows) and row 7 at the bottom (red's). Bytes: '.' empty,
# 'r'/'R' red man/king, 'b'/'B' black man/king. Pieces sit on dark
# squares only: (row + col) odd.

empty_cell : U8
empty_cell = 46

board_from_rows : List(Str) -> Str
board_from_rows = |rows| List.fold(rows, "", |acc, row| Str.concat(acc, row))

start_board : Str
start_board = board_from_rows([
    ".x.x.x.x",
    "x.x.x.x.",
    ".x.x.x.x",
    "........",
    "........",
    "o.o.o.o.",
    ".o.o.o.o",
    "o.o.o.o.",
])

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

is_red : U8 -> Bool
is_red = |cell| cell == 111 or cell == 79

is_black : U8 -> Bool
is_black = |cell| cell == 120 or cell == 88

is_king : U8 -> Bool
is_king = |cell| cell == 79 or cell == 88

is_man : U8 -> Bool
is_man = |cell| cell == 111 or cell == 120

is_enemy : U8, U8 -> Bool
is_enemy = |piece, cell|
    if is_red(piece) {
        is_black(cell)
    } else {
        is_red(cell)
    }

count_side : Str, Str -> U64
count_side = |board, side|
    List.fold(Str.to_utf8(board), 0, |acc, cell|
        if (side == "red" and is_red(cell)) or (side == "black" and is_black(cell)) {
            acc + 1
        } else {
            acc
        })

## Diagonal directions as tags: 0 = up-left, 1 = up-right,
## 2 = down-left, 3 = down-right (up = toward row 0, red's direction).
step_idx : U64, U64 -> Try(U64, {})
step_idx = |index, dir| {
    row = index / 8
    col = index % 8
    if dir == 0 and row > 0 and col > 0 {
        Ok(index - 9)
    } else if dir == 1 and row > 0 and col < 7 {
        Ok(index - 7)
    } else if dir == 2 and row < 7 and col > 0 {
        Ok(index + 7)
    } else if dir == 3 and row < 7 and col < 7 {
        Ok(index + 9)
    } else {
        Err({})
    }
}

dirs_for : U8 -> List(U64)
dirs_for = |piece|
    if is_king(piece) {
        [0, 1, 2, 3]
    } else if is_red(piece) {
        [0, 1]
    } else {
        [2, 3]
    }

king_row_for : U8, U64 -> Bool
king_row_for = |piece, index|
    if is_red(piece) {
        index / 8 == 0
    } else {
        index / 8 == 7
    }

king_of : U8 -> U8
king_of = |piece|
    if is_red(piece) {
        79
    } else {
        88
    }

# --- move generation ---------------------------------------------------------

## One diagonal step onto an empty square.
steps_from : Str, U64, U8 -> List(U64)
steps_from = |board, index, piece|
    List.fold(dirs_for(piece), [], |acc, dir|
        match step_idx(index, dir) {
            Ok(land) =>
                if cell_at(board, land) == empty_cell {
                    List.append(acc, land)
                } else {
                    acc
                }

            Err(_) => acc
        })

## The midpoint and landing of a jump in one direction, if the
## midpoint holds an enemy and the landing is empty.
jump_step : Str, U64, U8, U64 -> Try({ mid : U64, land : U64 }, {})
jump_step = |board, index, piece, dir|
    match step_idx(index, dir) {
        Ok(mid) =>
            if is_enemy(piece, cell_at(board, mid)) {
                match step_idx(mid, dir) {
                    Ok(land) =>
                        if cell_at(board, land) == empty_cell {
                            Ok({ mid: mid, land: land })
                        } else {
                            Err({})
                        }

                    Err(_) => Err({})
                }
            } else {
                Err({})
            }

        Err(_) => Err({})
    }

## Apply one step or one jump segment: move the piece (crowning a man
## that lands on its king row) and clear a jumped midpoint, which the
## geometry gives exactly — a jump spans 14 or 18 squares, a step 7
## or 9.
apply_segment : Str, U64, U64, U8 -> Str
apply_segment = |board, from, land, piece| {
    landed = if is_man(piece) and king_row_for(piece, land) { king_of(piece) } else { piece }
    moved = set_cell(set_cell(board, from, empty_cell), land, landed)
    delta = if land > from { land - from } else { from - land }
    if delta > 9 {
        set_cell(moved, (from + land) / 2, empty_cell)
    } else {
        moved
    }
}

## Every maximal jump chain for the piece at `index`: a chain ends
## when no further jump exists, or immediately when a man is crowned
## (crowning ends the turn, so a new king never continues a chain).
jump_chains : Str, U64, U8 -> List({ landings : List(U64), captured : List(U64) })
jump_chains = |board, index, piece|
    List.fold(dirs_for(piece), [], |acc, dir|
        match jump_step(board, index, piece, dir) {
            Ok(jump) => {
                crowned = is_man(piece) and king_row_for(piece, jump.land)
                landed_piece = if crowned { king_of(piece) } else { piece }
                board_after = apply_segment(board, index, jump.land, piece)
                if crowned {
                    List.append(acc, { landings: [jump.land], captured: [jump.mid] })
                } else {
                    rest = jump_chains(board_after, jump.land, landed_piece)
                    if List.is_empty(rest) {
                        List.append(acc, { landings: [jump.land], captured: [jump.mid] })
                    } else {
                        List.fold(rest, acc, |inner, tail|
                            List.append(inner, {
                                landings: List.prepend(tail.landings, jump.land),
                                captured: List.prepend(tail.captured, jump.mid),
                            }))
                    }
                }
            }

            Err(_) => acc
        })

## The indices of every piece belonging to a side.
side_indices : Str, Str -> List(U64)
side_indices = |board, side|
    List.fold(
        List.map_with_index(Str.to_utf8(board), |cell, index| { cell: cell, index: index }),
        [],
        |acc, entry|
            if (side == "red" and is_red(entry.cell)) or (side == "black" and is_black(entry.cell)) {
                List.append(acc, entry.index)
            } else {
                acc
            },
    )

## All legal moves for a side. Captures are forced: if any piece of
## the side can jump, only jumps are legal.
legal_moves : Str, Str -> List(Move)
legal_moves = |board, side| {
    indices = side_indices(board, side)
    jumps = List.fold(indices, [], |acc, index|
        List.fold(jump_chains(board, index, cell_at(board, index)), acc, |inner, chain|
            List.append(inner, { from: index, landings: chain.landings, captured: chain.captured })))
    if List.is_empty(jumps) {
        List.fold(indices, [], |acc, index|
            List.fold(steps_from(board, index, cell_at(board, index)), acc, |inner, land|
                List.append(inner, { from: index, landings: [land], captured: [] })))
    } else {
        jumps
    }
}

## Apply a whole move: clear the origin and every jumped piece, place
## the piece on its final landing, crowned if it ends as a man on its
## king row.
apply_move : Str, Move -> Str
apply_move = |board, move| {
    piece = cell_at(board, move.from)
    final = match List.last(move.landings) {
        Ok(land) => land
        Err(_) => move.from
    }
    landed = if is_man(piece) and king_row_for(piece, final) { king_of(piece) } else { piece }
    cleared = List.fold(move.captured, set_cell(board, move.from, empty_cell), |acc, index| set_cell(acc, index, empty_cell))
    set_cell(cleared, final, landed)
}

# --- lifecycle ---------------------------------------------------------------

init : U64 -> Model
init = |seed| {
    rng = if seed == 0 { 2685821657736338717 } else { seed }
    {
        local_only: seed == 18446744073709551615,
        phase: "playing",
        board: start_board,
        cursor: 40,
        selected: 0,
        sel: 0,
        chain: 0,
        rng: rng,
        plies: 0,
        red_captures: 0,
        black_captures: 0,
        turn: "red",
        difficulty: "easy",
        red: open_seat,
        black: open_seat,
        roster: [],
        note: "",
        level: 1,
        games: 0,
        hints: 0,
        forfeits: 0,
        refused_caps: [],
    }
}

## The side the campaign grades: black only when black alone is
## seated, otherwise red.
campaign_side : Model -> Str
campaign_side = |model| if model.black.pid != 0 and model.red.pid == 0 { "black" } else { "red" }

campaign_won : Model -> Bool
campaign_won = |model|
    (campaign_side(model) == "red" and model.phase == "won") or (campaign_side(model) == "black" and model.phase == "lost")

## Par rises with level and is higher on easier difficulties, so a
## win is worth less where the AI blunders more.
par : Model -> U64
par = |model| {
    ease = if model.difficulty == "easy" { 200 } else if model.difficulty == "medium" { 100 } else { 0 }
    900 + model.level * 100 + ease
}

grade_debt : Model -> U64
grade_debt = |model| model.hints * 50 + model.forfeits * 100

## 1000 plus the campaign side's score margin, minus hint/forfeit
## debt. The opening position scores 1000 before debt.
grade_points : Model -> U64
grade_points = |model| {
    side = campaign_side(model)
    mine = score_for(model, side)
    theirs = score_for(model, other_side(side))
    base =
        if mine >= theirs {
            1000 + (mine - theirs)
        } else if theirs - mine >= 1000 {
            0
        } else {
            1000 - (theirs - mine)
        }
    debt = grade_debt(model)
    if base > debt { base - debt } else { 0 }
}

grade : Model -> Str
grade = |model| {
    points = grade_points(model)
    target = par(model)
    if points >= target + 600 {
        "S"
    } else if points >= target + 400 {
        "A"
    } else if points >= target + 200 {
        "B"
    } else if points >= target {
        "C"
    } else if points + 200 >= target {
        "D"
    } else if points + 400 >= target {
        "E"
    } else {
        "F"
    }
}

difficulty_up : Str -> Str
difficulty_up = |level| if level == "easy" { "medium" } else { "hard" }

difficulty_down : Str -> Str
difficulty_down = |level| if level == "hard" { "medium" } else { "easy" }

## A new game on the same seats. Before any ply, reset only re-keeps
## the setup on the same seed (hint debt already spent stays spent).
## Mid-game, reset forfeits: debt carries, level and difficulty
## ease, and the seed advances so the AI cannot be replayed from
## memory. After a finish, reset/next escalates on a win at or
## above par, holds on a win below par, and eases on a loss or
## draw, always on a fresh seed with debt cleared. If only one side
## has a player and the other side moves first, the AI opens.
restart : Model -> Model
restart = |model|
    if model.phase == "playing" and model.plies == 0 {
        ai_fill({
            ..init(model.rng),
            local_only: model.local_only,
            red: model.red,
            black: model.black,
            roster: model.roster,
            difficulty: model.difficulty,
            level: model.level,
            games: model.games,
            hints: model.hints,
            forfeits: model.forfeits,
            note: "setup kept - same seed, no moves yet",
        })
    } else if model.phase == "playing" {
        level = if model.level > 1 { model.level - 1 } else { 1 }
        ai_fill({
            ..init(xorshift(xorshift(model.rng))),
            local_only: model.local_only,
            red: model.red,
            black: model.black,
            roster: model.roster,
            difficulty: difficulty_down(model.difficulty),
            level: level,
            games: if model.games < 99 { model.games + 1 } else { 99 },
            forfeits: if model.forfeits < 99 { model.forfeits + 1 } else { 99 },
            note: "forfeit: loss, -100 grade debt, level eases",
        })
    } else {
        won = campaign_won(model)
        escalate = won and grade_points(model) >= par(model)
        level =
            if escalate and model.level < 9 {
                model.level + 1
            } else if won {
                model.level
            } else if model.level > 1 {
                model.level - 1
            } else {
                1
            }
        difficulty =
            if escalate {
                difficulty_up(model.difficulty)
            } else if won {
                model.difficulty
            } else {
                difficulty_down(model.difficulty)
            }
        note =
            if escalate {
                "win at par: level ${level.to_str()}, ${difficulty}. New seed."
            } else if won {
                "win below par: level ${level.to_str()} again. New seed."
            } else {
                "loss or draw: level eases to ${level.to_str()}. New seed."
            }
        ai_fill({
            ..init(xorshift(xorshift(model.rng))),
            local_only: model.local_only,
            red: model.red,
            black: model.black,
            roster: model.roster,
            difficulty: difficulty,
            level: level,
            games: if model.games < 99 { model.games + 1 } else { 99 },
            note: note,
        })
    }

id_cohort_spec : Model -> Cohort.Spec
id_cohort_spec = |m| Cohort.cohort_for_difficulty(m.difficulty)

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => id_cohort_base_update(m, pid, raw)
        }
    } else {
        id_cohort_base_update(m, pid, raw)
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

                Err(_) =>
                    if pid == 0 and !model.local_only and string_field(event, "kind") == "SetBoard" {
                        apply_set_board(model, event)
                    } else {
                        input(model, pid, ev)
                    }
            }

        Err(_) => input(model, pid, ev)
    }

apply_set_board : Model, RocJson -> Model
apply_set_board = |model, event| {
    board = normalize_board(string_field(event, "board"), "")
    if !board_valid(board) {
        model
    } else {
        turn_str = string_field(event, "turn")
        turn =
            if turn_str == "black" {
                "black"
            } else if turn_str == "red" {
                "red"
            } else if num_field(event, "turn", 0) == 1 {
                "black"
            } else {
                "red"
            }
        {
            ..model,
            phase: "playing",
            board: board,
            turn: turn,
            selected: 0,
            chain: 0,
            red_captures: 0,
            black_captures: 0,
            note: "",
        }
    }
}

## Participant input: supports coordinate moves (from-square then
## landing-square), "reset"/"next", the difficulty commands
## "easy"/"medium"/"hard" before the first ply, "hint", "enter",
## and raw terminal keystrokes decoded into cursor controls. The
## host (participant 0) never plays. A participant without a seat
## takes the first open one on a recognized command; with both
## seats held their inputs change nothing, and so do move inputs
## from the side not to move. Junk and extra arguments are a loud
## ERROR with no state change beyond the note (and no seat claimed);
## a watcher, and junk from the side not to move, stay silent.
## The word commands are matched before keystroke decoding, so the
## WASD letters inside "hard"/"easy" never move the cursor.
error_model : Model -> Model
error_model = |model| { ..model, note: "ERROR: invalid command - no state change. See Buttons row." }

clear_error : Model -> Model
clear_error = |model| if Str.starts_with(model.note, "ERROR") { { ..model, note: "" } } else { model }

## A raw keystroke stream: cursor letters, space, Enter, hint and
## restart letters, and arrow-key escape sequences. Anything else
## typed as text must be an exact word or coordinate command, so
## junk and extra arguments cannot smuggle keystrokes in.
is_key_stream : Str -> Bool
is_key_stream = |ev| {
    bytes = Str.to_utf8(ev)
    !List.is_empty(bytes) and List.all(bytes, |byte|
        byte == 32 or byte == 9 or byte == 10 or byte == 13 or byte == 27 or byte == 91 or
            byte == 119 or byte == 97 or byte == 115 or byte == 100 or
            byte == 87 or byte == 65 or byte == 83 or byte == 68 or
            byte == 104 or byte == 72 or byte == 114 or byte == 82)
}

is_recognized : Str, Str -> Bool
is_recognized = |trimmed, ev|
    difficulty_command(trimmed) != "" or trimmed == "hint" or trimmed == "HINT" or trimmed == "?" or
        trimmed == "reset" or trimmed == "RESET" or trimmed == "next" or trimmed == "enter" or
        (match parse_coord_move(trimmed) {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }) or
        is_key_stream(ev)

input : Model, U64, Str -> Model
input = |model, pid, ev|
    if pid == 0 {
        model
    } else {
        trimmed = RocText.trim(ev)
        existing_side = side_of(model, pid)
        effective_side =
            if existing_side != "" {
                existing_side
            } else if model.red.pid == 0 {
                "red"
            } else if model.black.pid == 0 {
                "black"
            } else {
                ""
            }
        if effective_side == "" {
            model
        } else if !is_recognized(trimmed, ev) {
            if existing_side != "" and model.phase == "playing" and existing_side != model.turn {
                model
            } else {
                error_model(model)
            }
        } else {
            seated = clear_error(claim(model, pid))
            side = side_of(seated, pid)
            level = difficulty_command(trimmed)
            if level != "" {
                if seated.phase == "playing" and seated.plies == 0 {
                    set_difficulty(seated, level)
                } else {
                    error_model(seated)
                }
            } else if trimmed == "hint" or trimmed == "HINT" or trimmed == "?" {
                if seated.phase == "playing" and side == seated.turn {
                    hint_model(seated)
                } else if seated.phase == "playing" {
                    seated
                } else {
                    error_model(seated)
                }
            } else if trimmed == "next" {
                if seated.phase == "playing" {
                    error_model(seated)
                } else {
                    restart(seated)
                }
            } else if trimmed == "reset" or trimmed == "RESET" {
                if seated.phase == "playing" and side != seated.turn {
                    seated
                } else {
                    restart(seated)
                }
            } else if trimmed == "enter" {
                if seated.phase == "playing" and side == seated.turn {
                    if enter_effective(seated) {
                        confirm(seated)
                    } else {
                        error_model(seated)
                    }
                } else if seated.phase == "playing" {
                    seated
                } else {
                    error_model(seated)
                }
            } else if seated.phase == "playing" and side != seated.turn {
                seated
            } else {
                match parse_coord_move(trimmed) {
                    Ok(coord) =>
                        if seated.phase == "playing" {
                            moved = apply_coord_move(seated, side, coord.from, coord.to)
                            if moved == seated {
                                error_model(seated)
                            } else {
                                moved
                            }
                        } else {
                            error_model(seated)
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

## The difficulty a text command names, or "" when it names none.
difficulty_command : Str -> Str
difficulty_command = |text|
    if text == "easy" or text == "EASY" or text == "difficulty easy" {
        "easy"
    } else if text == "medium" or text == "MEDIUM" or text == "difficulty medium" {
        "medium"
    } else if text == "hard" or text == "HARD" or text == "difficulty hard" {
        "hard"
    } else {
        ""
    }

## A difficulty string the game can trust; anything else (including a
## snapshot written before difficulties existed) means easy.
normalize_difficulty : Str -> Str
normalize_difficulty = |text|
    if text == "medium" or text == "hard" {
        text
    } else {
        "easy"
    }

set_difficulty : Model, Str -> Model
set_difficulty = |model, level| { ..model, difficulty: level, note: "difficulty: ${level}" }

## Suggest a legal move for the side to move, best by the current
## difficulty's scoring (deterministically: no blunder draw, no
## jitter). Mid-chain only the continuation jumps are suggested.
## Nothing moves; only the note changes.
hint_model : Model -> Model
hint_model = |model|
    if model.phase != "playing" {
        model
    } else if model.hints >= 3 {
        { ..model, note: "ERROR: hint limit (3) reached - no state change." }
    } else {
        options = if model.chain == 1 { current_options(model) } else { legal_moves(model.board, model.turn) }
        if List.is_empty(options) {
            { ..model, note: "hint: no legal moves" }
        } else {
            { ..model, hints: model.hints + 1, note: hint_text(best_move(model.board, model.turn, model.difficulty, options)) }
        }
    }

hint_text : Move -> Str
hint_text = |move| {
    sep = if List.is_empty(move.captured) { "-" } else { "x" }
    extra = if List.len(move.captured) > 1 { " captures ${List.len(move.captured).to_str()}" } else { "" }
    "hint: ${square_name(move.from)}${sep}${square_name(final_landing(move))}${extra}"
}

square_name : U64 -> Str
square_name = |index| {
    file = List.get(["a", "b", "c", "d", "e", "f", "g", "h"], index % 8) ?? "a"
    "${file}${(8 - index / 8).to_str()}"
}

parse_coord_move : Str -> Try({ from : U64, to : U64 }, {})
parse_coord_move = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) == 4 {
        f1 = List.get(bytes, 0) ?? 0
        r1 = List.get(bytes, 1) ?? 0
        f2 = List.get(bytes, 2) ?? 0
        r2 = List.get(bytes, 3) ?? 0
        if f1 >= 97 and f1 <= 104 and r1 >= 49 and r1 <= 56 and f2 >= 97 and f2 <= 104 and r2 >= 49 and r2 <= 56 {
            from_sq = (56 - r1).to_u64() * 8 + (f1 - 97).to_u64()
            to_sq = (56 - r2).to_u64() * 8 + (f2 - 97).to_u64()
            Ok({ from: from_sq, to: to_sq })
        } else {
            Err({})
        }
    } else {
        Err({})
    }
}

apply_coord_move : Model, Str, U64, U64 -> Model
apply_coord_move = |model, side, from, to| {
    options =
        if model.chain == 1 {
            if from == model.sel {
                piece = cell_at(model.board, model.sel)
                List.map(jump_chains(model.board, model.sel, piece), |chain| {
                    from: model.sel,
                    landings: chain.landings,
                    captured: chain.captured,
                })
            } else {
                []
            }
        } else {
            List.keep_if(legal_moves(model.board, side), |m| m.from == from)
        }
    exact_full = List.keep_if(options, |m| final_landing(m) == to)
    match List.first(exact_full) {
        Ok(chosen) => {
            board_after = apply_move(model.board, chosen)
            complete_turn_coord(add_captures({ ..model, board: board_after, selected: 0, chain: 0, plies: model.plies + 1 }, side, List.len(chosen.captured)))
        }

        Err(_) => {
            first_seg = List.keep_if(options, |m| first_landing(m) == to)
            match List.first(first_seg) {
                Ok(chosen) => {
                    piece = cell_at(model.board, from)
                    board_after = apply_segment(model.board, from, to, piece)
                    segment_captures = if List.is_empty(chosen.captured) { 0 } else { 1 }
                    if List.len(chosen.landings) > 1 {
                        add_captures({ ..model, board: board_after, selected: 1, sel: to, chain: 1 }, side, segment_captures)
                    } else {
                        complete_turn_coord(add_captures({ ..model, board: board_after, selected: 0, chain: 0, plies: model.plies + 1 }, side, segment_captures))
                    }
                }

                Err(_) => model
            }
        }
    }
}

final_landing : Move -> U64
final_landing = |move|
    match List.last(move.landings) {
        Ok(land) => land
        Err(_) => move.from
    }

## Seat a participant in the first open seat, red before black. A
## participant already seated, or arriving with both seats held, leaves
## the seats as they are.
claim : Model, U64 -> Model
claim = |model, pid|
    if model.red.pid == pid or model.black.pid == pid {
        model
    } else if model.red.pid == 0 {
        { ..model, red: { pid: pid, name: roster_name(model, pid) } }
    } else if model.black.pid == 0 {
        { ..model, black: { pid: pid, name: roster_name(model, pid) } }
    } else {
        model
    }

side_of : Model, U64 -> Str
side_of = |model, pid|
    if pid != 0 and model.red.pid == pid {
        "red"
    } else if pid != 0 and model.black.pid == pid {
        "black"
    } else {
        ""
    }

seat_of : Model, Str -> Seat
seat_of = |model, side| if side == "red" { model.red } else { model.black }

other_side : Str -> Str
other_side = |side| if side == "red" { "black" } else { "red" }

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
## (red before black) if not already seated.
joined : Model, U64, Str -> Model
joined = |model, pid, name| {
    shown = if name == "" { "p${pid.to_str()}" } else { name }
    others = List.keep_if(model.roster, |entry| entry.pid != pid)
    kept = if List.len(others) >= max_roster { List.drop_first(others, 1) } else { others }
    with_roster = {
        ..model,
        roster: List.append(kept, { pid: pid, name: shown }),
        red: rename(model.red, pid, shown),
        black: rename(model.black, pid, shown),
    }
    claim(with_roster, pid)
}

rename : Seat, U64, Str -> Seat
rename = |seat, pid, name| if seat.pid == pid { { pid: pid, name: name } } else { seat }

## A player who leaves opens their seat and says so on the board; if it
## was their move and the other side still has a player, the AI moves
## for them at once, so the game neither stalls nor loses its place.
left : Model, U64 -> Model
left = |model, pid| {
    base = { ..model, roster: List.keep_if(model.roster, |entry| entry.pid != pid) }
    if model.red.pid == pid {
        ai_fill({ ..base, red: open_seat, note: "red left: AI plays red" })
    } else if model.black.pid == pid {
        ai_fill({ ..base, black: open_seat, note: "black left: AI plays black" })
    } else {
        base
    }
}

apply_key : Model, Key -> Model
apply_key = |model, key|
    if model.phase == "playing" {
        match key {
            Up | Char("w") | Char("W") => move_cursor(model, 0)
            Right | Char("d") | Char("D") => move_cursor(model, 1)
            Down | Char("s") | Char("S") => move_cursor(model, 2)
            Left | Char("a") | Char("A") => move_cursor(model, 3)
            Enter | Char(" ") => confirm(model)
            Char("h") | Char("H") => hint_model(model)
            _ => model
        }
    } else {
        match key {
            Enter | Char("r") | Char("R") => restart(model)
            _ => model
        }
    }

move_cursor : Model, U64 -> Model
move_cursor = |model, dir| {
    row = model.cursor / 8
    col = model.cursor % 8
    if dir == 0 and row > 0 {
        { ..model, cursor: model.cursor - 8 }
    } else if dir == 2 and row < 7 {
        { ..model, cursor: model.cursor + 8 }
    } else if dir == 3 and col > 0 {
        { ..model, cursor: model.cursor - 1 }
    } else if dir == 1 and col < 7 {
        { ..model, cursor: model.cursor + 1 }
    } else {
        model
    }
}

## Enter/Space: select a piece of the side to move under the cursor,
## deselect it by confirming on it again, or confirm the landing square
## under the cursor. Mid-chain the selection is locked to the jumping
## piece.
confirm : Model -> Model
confirm = |model|
    if model.phase != "playing" {
        restart(model)
    } else if model.selected == 0 {
        if is_side(cell_at(model.board, model.cursor), model.turn) and List.any(legal_moves(model.board, model.turn), |move| move.from == model.cursor) {
            { ..model, selected: 1, sel: model.cursor }
        } else {
            model
        }
    } else if model.cursor == model.sel and model.chain == 0 {
        { ..model, selected: 0 }
    } else {
        candidates = List.keep_if(current_options(model), |move| first_landing(move) == model.cursor)
        match List.first(candidates) {
            Ok(chosen) => {
                piece = cell_at(model.board, model.sel)
                board_after = apply_segment(model.board, model.sel, model.cursor, piece)
                segment_captures = if List.is_empty(chosen.captured) { 0 } else { 1 }
                if List.len(chosen.landings) > 1 {
                    add_captures({ ..model, board: board_after, sel: model.cursor, chain: 1 }, model.turn, segment_captures)
                } else {
                    complete_turn(add_captures({ ..model, board: board_after, selected: 0, chain: 0, plies: model.plies + 1 }, model.turn, segment_captures))
                }
            }

            Err(_) => model
        }
    }

## The moves the selected piece may still make: mid-chain only the
## continuation jumps, otherwise its full legal moves.
current_options : Model -> List(Move)
current_options = |model|
    if model.chain == 1 {
        piece = cell_at(model.board, model.sel)
        List.map(jump_chains(model.board, model.sel, piece), |chain| {
            from: model.sel,
            landings: chain.landings,
            captured: chain.captured,
        })
    } else {
        List.keep_if(legal_moves(model.board, model.turn), |move| move.from == model.sel)
    }

## Whether `enter` would do something right now: select a movable
## piece, deselect, or confirm a landing. The Buttons row lists
## `enter` only then, and typing it otherwise is an ERROR.
enter_effective : Model -> Bool
enter_effective = |model|
    if model.phase != "playing" {
        Bool.False
    } else if model.selected == 0 {
        List.any(legal_moves(model.board, model.turn), |move| move.from == model.cursor)
    } else if model.cursor == model.sel and model.chain == 0 {
        Bool.True
    } else {
        List.any(current_options(model), |move| first_landing(move) == model.cursor)
    }

## Verbatim state-aware buttons: exactly the text commands valid
## right now for the side to move (cursor letters that would move,
## enter while effective, hint while hints remain, difficulty
## before the first ply, reset; next/reset once finished). Every
## label typed exactly as shown is accepted; coordinate moves may
## also be typed directly.
buttons : Model -> List(Str)
buttons = |model|
    if model.phase != "playing" {
        ["next", "reset"]
    } else {
        row = model.cursor / 8
        col = model.cursor % 8
        btn_up = if row > 0 { ["w"] } else { [] }
        btn_left = if col > 0 { ["a"] } else { [] }
        btn_down = if row < 7 { ["s"] } else { [] }
        btn_right = if col < 7 { ["d"] } else { [] }
        enter_cmd = if enter_effective(model) { ["enter"] } else { [] }
        hint_cmd = if model.hints < 3 { ["hint"] } else { [] }
        difficulty_cmds = if model.plies == 0 { ["easy", "medium", "hard"] } else { [] }
        List.concat(
            btn_up,
            List.concat(
                btn_left,
                List.concat(
                    btn_down,
                    List.concat(btn_right, List.concat(enter_cmd, List.concat(hint_cmd, List.concat(difficulty_cmds, ["reset"])))),
                ),
            ),
        )
    }

is_side : U8, Str -> Bool
is_side = |cell, side| if side == "red" { is_red(cell) } else { is_black(cell) }

first_landing : Move -> U64
first_landing = |move|
    match List.first(move.landings) {
        Ok(land) => land
        Err(_) => move.from
    }

## Credit captures to the side that made them, for the live score.
## Every path that puts a move on the board goes through here: cursor
## confirms and coordinate moves count each jump segment as it lands,
## the AI counts its whole move at once.
add_captures : Model, Str, U64 -> Model
add_captures = |model, side, count|
    if count == 0 {
        model
    } else if side == "red" {
        { ..model, red_captures: model.red_captures + count }
    } else {
        { ..model, black_captures: model.black_captures + count }
    }

## A player's move is on the board and the turn passes. If the side
## now to move is pieceless or stuck, the mover wins. If that side has
## no player, the AI replies at once. `phase` is red's result: "won"
## when red wins, "lost" when black does.
## At 200 plies an undecided game is adjudicated on score, so
## shuffling kings cannot stall a game (or a grade) forever.
adjudicated_phase : Model -> Str
adjudicated_phase = |model|
    if score_for(model, "red") > score_for(model, "black") {
        "won"
    } else if score_for(model, "black") > score_for(model, "red") {
        "lost"
    } else {
        "draw"
    }

complete_turn : Model -> Model
complete_turn = |model| {
    mover = model.turn
    passed = { ..model, turn: other_side(mover), note: "" }
    if side_beaten(passed.board, passed.turn) {
        { ..passed, phase: win_phase(mover) }
    } else if passed.plies >= 200 {
        { ..passed, phase: adjudicated_phase(passed) }
    } else if seat_of(passed, passed.turn).pid == 0 {
        ai_turn(passed)
    } else {
        passed
    }
}

complete_turn_coord : Model -> Model
# Presence-aware games use the same AI as the cursor. A host without
# presence can still send alternating coordinates for two distinct pids.
complete_turn_coord = |model| if !List.is_empty(model.roster) {
    complete_turn(model)
} else {
    mover = model.turn
    passed = { ..model, turn: other_side(mover), note: "" }
    if side_beaten(passed.board, passed.turn) {
        { ..passed, phase: win_phase(mover) }
    } else if passed.plies >= 200 {
        { ..passed, phase: adjudicated_phase(passed) }
    } else {
        passed
    }
}

side_beaten : Str, Str -> Bool
side_beaten = |board, side| count_side(board, side) == 0 or List.is_empty(legal_moves(board, side))

win_phase : Str -> Str
win_phase = |side| if side == "red" { "won" } else { "lost" }

## The AI moves for the side to move at the model's difficulty;
## mid-chain it must finish the chain its piece started.
ai_turn : Model -> Model
ai_turn = |model| {
    side = model.turn
    moves =
        if model.chain == 1 {
            piece = cell_at(model.board, model.sel)
            List.map(jump_chains(model.board, model.sel, piece), |chain| { from: model.sel, landings: chain.landings, captured: chain.captured })
        } else {
            legal_moves(model.board, side)
        }
    if List.is_empty(moves) {
        model
    } else {
        choice = ai_pick_at(model.board, model.rng, side, moves, model.difficulty)
        board_after = apply_move(model.board, choice.move)
        settled = add_captures({ ..model, board: board_after, rng: choice.rng, plies: model.plies + 1, turn: other_side(side), selected: 0, chain: 0 }, side, List.len(choice.move.captured))
        if side_beaten(board_after, settled.turn) {
            { ..settled, phase: win_phase(side) }
        } else if settled.plies >= 200 {
            { ..settled, phase: adjudicated_phase(settled) }
        } else {
            settled
        }
    }
}

## When the side to move has no player but the other side has one, the
## AI moves now (after a leave, or opening a restarted game).
ai_fill : Model -> Model
ai_fill = |model|
    if model.phase == "playing" and seat_of(model, model.turn).pid == 0 and seat_of(model, other_side(model.turn)).pid != 0 {
        ai_turn(model)
    } else {
        model
    }

# --- the weak AI ---------------------------------------------------------------

piece_value : U8 -> U64
piece_value = |cell|
    if is_king(cell) {
        300
    } else {
        100
    }

## Live score: material on the board plus 100 per capture made.
material : Str, Str -> U64
material = |board, side|
    List.fold(Str.to_utf8(board), 0, |acc, cell|
        if is_side(cell, side) {
            acc + piece_value(cell)
        } else {
            acc
        })

captures_for : Model, Str -> U64
captures_for = |model, side| if side == "red" { model.red_captures } else { model.black_captures }

score_for : Model, Str -> U64
score_for = |model, side| material(model.board, side) + captures_for(model, side) * 100

## One ply of greed, nothing more: the material captured by this move,
## a small bonus for crowning, and a whisper for advancing a man.
## Whether the moved piece hangs, whether the move opens a line, what
## the opponent threatens — none of it is considered.
score_move : Str, Move -> U64
score_move = |board, move| {
    captured_value = List.fold(move.captured, 0, |acc, index| acc + piece_value(cell_at(board, index)))
    piece = cell_at(board, move.from)
    final = match List.last(move.landings) {
        Ok(land) => land
        Err(_) => move.from
    }
    crown_bonus = if is_man(piece) and king_row_for(piece, final) { 40 } else { 0 }
    advance = if piece == 120 { (final / 8) * 2 } else if piece == 111 { (7 - final / 8) * 2 } else { 0 }
    captured_value + crown_bonus + advance
}

## Pick a move for `side` at easy difficulty, exactly as the game
## always has. One draw in four plays a uniformly random legal move
## (the blunder draw). Otherwise the highest one-ply score wins, with
## uniform jitter of 0..40 on every score — enough that the AI
## regularly prefers a worse capture or a pointless advance, and
## never enough to make it look ahead.
ai_choose : Str, U64, Str -> { move : Move, rng : U64 }
ai_choose = |board, rng, side| ai_pick(board, rng, legal_moves(board, side))

ai_pick : Str, U64, List(Move) -> { move : Move, rng : U64 }
ai_pick = |board, rng, moves| {
    fallback = { from: 0, landings: [], captured: [] }
    first_move = match List.first(moves) {
        Ok(move) => move
        Err(_) => fallback
    }
    rng_drawn = xorshift(rng)
    if List.is_empty(moves) {
        { move: fallback, rng: rng_drawn }
    } else if rng_drawn % 4 == 0 {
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
                score = score_move(board, move) + (drawn % 41)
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

## Pick a move at a difficulty. Easy is `ai_pick` untouched, random
## draw, jitter and RNG consumption included. Medium and hard are
## deterministic: no random-move draw, no jitter, the RNG passes
## through unchanged, and ties keep the first best move.
ai_choose_at : Str, U64, Str, Str -> { move : Move, rng : U64 }
ai_choose_at = |board, rng, side, difficulty| ai_pick_at(board, rng, side, legal_moves(board, side), difficulty)

ai_pick_at : Str, U64, Str, List(Move), Str -> { move : Move, rng : U64 }
ai_pick_at = |board, rng, side, moves, difficulty|
    if difficulty == "medium" or difficulty == "hard" {
        if List.is_empty(moves) {
            { move: { from: 0, landings: [], captured: [] }, rng: rng }
        } else {
            { move: best_move(board, side, difficulty, moves), rng: rng }
        }
    } else {
        ai_pick(board, rng, moves)
    }

## The best of `moves` by the difficulty's scoring, deterministically.
## This is also what `hint` suggests, so a hint at easy is the greedy
## move without the blunder draw or jitter that weaken the AI itself.
best_move : Str, Str, Str, List(Move) -> Move
best_move = |board, side, difficulty, moves| {
    fallback = { from: 0, landings: [], captured: [] }
    first_move = match List.first(moves) {
        Ok(move) => move
        Err(_) => fallback
    }
    scored = List.fold(moves, { best: first_move, best_score: 0, seen: 0 }, |acc, move| {
        score = move_score(board, move, side, difficulty)
        if acc.seen == 0 or score > acc.best_score {
            { best: move, best_score: score, seen: acc.seen + 1 }
        } else {
            { best: acc.best, best_score: acc.best_score, seen: acc.seen + 1 }
        }
    })
    scored.best
}

move_score : Str, Move, Str, Str -> U64
move_score = |board, move, side, difficulty|
    if difficulty == "medium" or difficulty == "hard" {
        strong_score(board, move, side, difficulty)
    } else {
        score_move(board, move)
    }

## Medium/hard move value: the board evaluation after the opponent's
## best one-ply reply, so a piece left hanging to a recapture counts
## in full against the move. Hard then also credits our best
## counter-move after that reply. A move that leaves the opponent
## pieceless or stuck wins outright; a reply that does the same to
## us loses outright.
strong_score : Str, Move, Str, Str -> U64
strong_score = |board, move, side, difficulty| {
    after = apply_move(board, move)
    opp = other_side(side)
    if side_beaten(after, opp) {
        100000
    } else {
        List.fold(legal_moves(after, opp), 100000, |worst, reply| {
            value = reply_value(after, reply, side, difficulty)
            if value < worst { value } else { worst }
        })
    }
}

reply_value : Str, Move, Str, Str -> U64
reply_value = |board, reply, side, difficulty| {
    after = apply_move(board, reply)
    if side_beaten(after, side) {
        0
    } else if difficulty == "hard" {
        List.fold(legal_moves(after, side), 0, |best, counter| {
            counter_after = apply_move(after, counter)
            value = if side_beaten(counter_after, other_side(side)) { 100000 } else { eval_board(counter_after, side, difficulty) }
            if value > best { value } else { best }
        })
    } else {
        eval_board(after, side, difficulty)
    }
}

## Material plus positional terms, from `side`'s point of view,
## offset by 10000 so the U64 score never underflows (the largest
## possible deficit is well under the offset). Crowning is worth the
## king's material at both levels; hard adds a further king bonus,
## triple the advance weight, and a centre bonus.
eval_board : Str, Str, Str -> U64
eval_board = |board, side, difficulty| {
    mine = material(board, side) + positional(board, side, difficulty)
    theirs = material(board, other_side(side)) + positional(board, other_side(side), difficulty)
    if mine >= theirs {
        10000 + (mine - theirs)
    } else {
        10000 - (theirs - mine)
    }
}

positional : Str, Str, Str -> U64
positional = |board, side, difficulty|
    List.fold(
        List.map_with_index(Str.to_utf8(board), |cell, index| { cell: cell, index: index }),
        0,
        |acc, entry|
            if is_side(entry.cell, side) {
                acc + piece_positional(entry.cell, entry.index, difficulty)
            } else {
                acc
            },
    )

piece_positional : U8, U64, Str -> U64
piece_positional = |cell, index, difficulty| {
    row = index / 8
    col = index % 8
    centre = if difficulty == "hard" and row >= 2 and row <= 5 and col >= 2 and col <= 5 { 20 } else { 0 }
    king_bonus = if difficulty == "hard" { 60 } else { 0 }
    per_row = if difficulty == "hard" { 6 } else { 2 }
    if is_king(cell) {
        king_bonus + centre
    } else {
        advanced = if is_red(cell) { 7 - row } else { row }
        advanced * per_row + centre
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
frame_width = 64

frame_height : U64
frame_height = 18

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
    side = campaign_side(model)
    foe = other_side(side)
    hud = "CHECKERS level ${model.level.to_str()} ${model.difficulty} R${score_for(model, "red").to_str()} B${score_for(model, "black").to_str()}"
    goal = "GOAL: ${side} captures or blocks ${foe}; win at par ${par(model).to_str()} to level up"
    danger = "DANGER: captures forced; hint -50 grade (max 3); reset forfeits"
    score_line = "SCORE: red ${score_for(model, "red").to_str()} black ${score_for(model, "black").to_str()} points ${grade_points(model).to_str()} debt ${grade_debt(model).to_str()}"
    grade_line =
        if model.phase == "playing" {
            "GRADE: ${grade(model)} provisional - par ${par(model).to_str()}, level ${model.level.to_str()}"
        } else {
            "GRADE: ${grade(model)} final - par ${par(model).to_str()}, level ${model.level.to_str()}"
        }
    base = Screen.put_text(Screen.new(frame_width, frame_height), 0, 0, hud, plain)
    goaled = Screen.put_text(base, 0, 1, goal, plain)
    dangered = Screen.put_text(goaled, 0, 2, danger, plain)
    scored = Screen.put_text(dangered, 0, 3, score_line, plain)
    graded = Screen.put_text(scored, 0, 4, grade_line, plain)
    header = Screen.put_text(graded, 0, 5, "   a  b  c  d  e  f  g  h", plain)
    ranked = List.fold([0, 1, 2, 3, 4, 5, 6, 7], header, |screen, row|
        Screen.put_text(screen, 0, 6 + row, (8 - row).to_str(), plain))
    cells = List.fold(
        List.map_with_index(Str.to_utf8(model.board), |cell, index| { cell: cell, index: index }),
        ranked,
        |screen, entry|
            Screen.put_text(screen, 2 + (entry.index % 8) * 3, 6 + entry.index / 8, glyph_for(entry.cell, entry.index), style_for(entry.cell)),
    )
    marked = if model.selected == 1 { mark(cells, model.sel, 46) } else { cells }
    cursored = mark(marked, model.cursor, 226)
    status = Screen.put_text(cursored, 0, 14, status_text(model), plain)
    note_text = if model.note == "" { "arrows/WASD + ENTER, or type coordinates" } else { model.note }
    noted = Screen.put_text(status, 0, 15, note_text, plain)
    seated = Screen.put_text(noted, 0, 16, "R:${short(seat_label(model.red))} B:${short(seat_label(model.black))}", plain)
    Screen.put_text(seated, 0, 17, "Buttons: ${Str.join_with(buttons(model), " ")}", plain)
}

## Who plays a side: the seated player's name, or the AI.
seat_label : Seat -> Str
seat_label = |seat| if seat.pid == 0 { "AI" } else { seat.name }

## Seat names are shortened to fit their row.
short : Str -> Str
short = |text| Screen.fit(text, 4).text

## o/O are red (the human), x/X are black (the AI); capitals are
## kings. A dot marks an empty dark square.
glyph_for : U8, U64 -> Str
glyph_for = |cell, index|
    if cell == 111 {
        " o "
    } else if cell == 79 {
        " O "
    } else if cell == 120 {
        " x "
    } else if cell == 88 {
        " X "
    } else if (index / 8 + index % 8) % 2 == 1 {
        " . "
    } else {
        "   "
    }

style_for : U8 -> { fg : U8, bg : U8, bold : Bool }
style_for = |cell|
    if is_red(cell) {
        { fg: 203, bg: 0, bold: is_king(cell) }
    } else if is_black(cell) {
        { fg: 245, bg: 0, bold: is_king(cell) }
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
    Screen.put_text(Screen.put_text(screen, 2 + col * 3, 6 + row, "[", style), 4 + col * 3, 6 + row, "]", style)
}

status_text : Model -> Str
status_text = |model| {
    versus = model.red.pid != 0 and model.black.pid != 0
    black_solo = model.black.pid != 0 and model.red.pid == 0
    if model.phase == "draw" {
        "DRAW! ENTER = new game"
    } else if model.phase == "won" {
        if versus { "RED WINS! ENTER = new game" } else if black_solo { "AI WINS - ENTER to retry" } else { "YOU WIN! ENTER = new game" }
    } else if model.phase == "lost" {
        if versus { "BLACK WINS! ENTER = new game" } else if black_solo { "YOU WIN! ENTER = new game" } else { "AI WINS - ENTER to retry" }
    } else if model.chain == 1 {
        "jump again: pick a square"
    } else if model.selected == 1 {
        "selected: pick a landing"
    } else if versus or black_solo {
        "${model.turn} to play"
    } else {
        "your move: red to play"
    }
}

# --- records, wants, snapshot --------------------------------------------------

result_outcome : Model -> Str
result_outcome = |model|
    if model.phase == "won" {
        "red_wins"
    } else if model.phase == "lost" {
        "black_wins"
    } else if model.phase == "draw" {
        "draw"
    } else {
        "in_progress"
    }

result_summary : Model -> Str
result_summary = |model|
    if model.phase == "won" {
        "Red wins checkers in ${model.plies.to_str()} plies"
    } else if model.phase == "lost" {
        "Black wins checkers in ${model.plies.to_str()} plies"
    } else if model.phase == "draw" {
        "Checkers drawn at ${model.plies.to_str()} plies"
    } else {
        "Checkers in progress (${model.plies.to_str()} plies, ${model.turn} to move)"
    }

# Board indexes a touch host may highlight. Start squares can repeat for
# pieces with several legal moves. After selection show only next landings.
tap_choices : Model -> List(U64)
tap_choices = |model|
    if model.phase != "playing" {
        []
    } else if model.selected == 1 {
        List.map(current_options(model), first_landing)
    } else {
        List.map(legal_moves(model.board, model.turn), |m| m.from)
    }

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), id_cohort_spec(m))

id_raw_records : Model -> Str
id_raw_records = |model| encode_or_crash(
    RocJson.Object([
        { key: "choices", value: RocJson.Array(List.map(tap_choices(model), |i| RocJson.Number(i.to_str()))) },
        { key: "red", value: RocJson.Number(count_side(model.board, "red").to_str()) },
        { key: "black", value: RocJson.Number(count_side(model.board, "black").to_str()) },
        { key: "difficulty", value: RocJson.String(model.difficulty) },
        { key: "red_score", value: RocJson.Number(score_for(model, "red").to_str()) },
        { key: "black_score", value: RocJson.Number(score_for(model, "black").to_str()) },
        { key: "red_material", value: RocJson.Number(material(model.board, "red").to_str()) },
        { key: "black_material", value: RocJson.Number(material(model.board, "black").to_str()) },
        { key: "red_captures", value: RocJson.Number(model.red_captures.to_str()) },
        { key: "black_captures", value: RocJson.Number(model.black_captures.to_str()) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "plies", value: RocJson.Number(model.plies.to_str()) },
        { key: "turn", value: RocJson.String(model.turn) },
        { key: "board", value: RocJson.String(model.board) },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "par", value: RocJson.Number(par(model).to_str()) },
        { key: "grade", value: RocJson.String(if model.phase == "playing" { "none" } else { grade(model) }) },
        { key: "grade_points", value: RocJson.Number(grade_points(model).to_str()) },
        { key: "debt", value: RocJson.Number(grade_debt(model).to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "forfeits", value: RocJson.Number(model.forfeits.to_str()) },
        { key: "games", value: RocJson.Number(model.games.to_str()) },
        { key: "red_player", value: RocJson.String(seat_label(model.red)) },
        { key: "black_player", value: RocJson.String(seat_label(model.black)) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("checkers") },
                { key: "result_kind", value: RocJson.String("match") },
                { key: "players", value: RocJson.Array([RocJson.String(seat_label(model.red)), RocJson.String(seat_label(model.black))]) },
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
## the opening position rather than trapping. Difficulty and capture
## counts round-trip; a snapshot written before they existed restores
## at easy with no captures credited. Campaign fields are appended
## only when non-default, so an ordinary default-campaign snapshot is
## byte-identical to the legacy form and legacy snapshots restore
## exactly as before. `restore` bounds forged fields to reachable
## values (campaign consistency, capture counts against the pieces
## actually missing, a board the rules could produce, a phase the
## board supports) and rejects the whole snapshot to a fresh game
## when they are exceeded.
snapshot : Model -> Str
snapshot = |model| {
    base = [
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "board", value: RocJson.String(model.board) },
        { key: "cursor", value: RocJson.Number(model.cursor.to_str()) },
        { key: "selected", value: RocJson.Number(model.selected.to_str()) },
        { key: "sel", value: RocJson.Number(model.sel.to_str()) },
        { key: "chain", value: RocJson.Number(model.chain.to_str()) },
        { key: "rng", value: RocJson.Number(model.rng.to_str()) },
        { key: "plies", value: RocJson.Number(model.plies.to_str()) },
        { key: "red_captures", value: RocJson.Number(model.red_captures.to_str()) },
        { key: "black_captures", value: RocJson.Number(model.black_captures.to_str()) },
        { key: "turn", value: RocJson.String(model.turn) },
        { key: "difficulty", value: RocJson.String(model.difficulty) },
        { key: "red_pid", value: RocJson.Number(model.red.pid.to_str()) },
        { key: "red_name", value: RocJson.String(model.red.name) },
        { key: "black_pid", value: RocJson.Number(model.black.pid.to_str()) },
        { key: "black_name", value: RocJson.String(model.black.name) },
    ]
    campaign =
        if model.level == 1 and model.games == 0 and model.hints == 0 and model.forfeits == 0 {
            []
        } else {
            [
                { key: "level", value: RocJson.Number(model.level.to_str()) },
                { key: "games", value: RocJson.Number(model.games.to_str()) },
                { key: "hints", value: RocJson.Number(model.hints.to_str()) },
                { key: "forfeits", value: RocJson.Number(model.forfeits.to_str()) },
            ]
        }
    fields = List.concat(base, campaign)
    saved = if model.local_only {
        List.append(fields, { key: "local_only", value: RocJson.Number("1") })
    } else {
        fields
    }
    encode_or_crash(RocJson.Object(saved))
}

## A board the rules could produce: at most twelve pieces a side
## and no man sitting on its king row (it would have been crowned
## on arrival).
board_valid : Str -> Bool
board_valid = |board| {
    cells = List.map_with_index(Str.to_utf8(board), |cell, index| { cell: cell, index: index })
    placed = List.all(cells, |entry|
        !(entry.cell == 111 and entry.index / 8 == 0) and !(entry.cell == 120 and entry.index / 8 == 7))
    List.len(cells) == 64 and placed and count_side(board, "red") <= 12 and count_side(board, "black") <= 12
}

restore : Str -> Model
restore = |text|
    match RocJson.decode(text) {
        Err(_) => init(0)
        Ok(event) => {
            fresh = init(0)
            phase_field = string_field(event, "phase")
            phase = if phase_field == "won" or phase_field == "lost" or phase_field == "draw" { phase_field } else { "playing" }
            board = board_field(event)
            turn = if string_field(event, "turn") == "black" { "black" } else { "red" }
            chain = if num_field(event, "chain", fresh.chain) == 1 { 1 } else { 0 }
            red_captures = num_field(event, "red_captures", fresh.red_captures)
            black_captures = num_field(event, "black_captures", fresh.black_captures)
            plies_raw = num_field(event, "plies", fresh.plies)
            plies = if phase == "playing" { clamp(plies_raw, 0, 199) } else { clamp(plies_raw, 0, 200) }
            level = num_field(event, "level", 1)
            games = num_field(event, "games", 0)
            hints = num_field(event, "hints", 0)
            forfeits = num_field(event, "forfeits", 0)
            campaign_ok = level >= 1 and level <= 9 and games <= 99 and hints <= 3 and forfeits <= games and level <= games + 1
            captures_ok = red_captures + count_side(board, "black") <= 12 and black_captures + count_side(board, "red") <= 12
            red_score = material(board, "red") + red_captures * 100
            black_score = material(board, "black") + black_captures * 100
            phase_ok =
                if phase == "won" {
                    side_beaten(board, "black") or (plies >= 200 and red_score > black_score)
                } else if phase == "lost" {
                    side_beaten(board, "red") or (plies >= 200 and black_score > red_score)
                } else if phase == "draw" {
                    plies >= 200 and red_score == black_score
                } else {
                    count_side(board, "red") > 0 and count_side(board, "black") > 0 and
                        (chain == 1 or !List.is_empty(legal_moves(board, turn)))
                }
            red_seat = restored_seat(event, "red_pid", "red_name")
            black_seat = restored_seat(event, "black_pid", "black_name")
            rng_raw = num_field(event, "rng", fresh.rng)
            if !campaign_ok or !board_valid(board) or !captures_ok or !phase_ok {
                init(0)
            } else {
                {
                    local_only: num_field(event, "local_only", 0) == 1,
                    phase: phase,
                    board: board,
                    cursor: clamp(num_field(event, "cursor", fresh.cursor), 0, 63),
                    selected: if num_field(event, "selected", fresh.selected) == 1 { 1 } else { 0 },
                    sel: clamp(num_field(event, "sel", fresh.sel), 0, 63),
                    chain: chain,
                    rng: if rng_raw == 0 { fresh.rng } else { rng_raw },
                    plies: plies,
                    red_captures: red_captures,
                    black_captures: black_captures,
                    turn: turn,
                    difficulty: normalize_difficulty(string_field(event, "difficulty")),
                    red: red_seat,
                    black: if black_seat.pid != 0 and black_seat.pid == red_seat.pid { open_seat } else { black_seat },
                    roster: [],
                    note: "",
                    level: level,
                    games: games,
                    hints: hints,
                    forfeits: forfeits,
                    refused_caps: [],
                }
            }
        }
    }

normalize_piece : U8 -> U8
normalize_piece = |b|
    if b == 114 {
        111
    } else if b == 82 {
        79
    } else if b == 98 {
        120
    } else if b == 66 {
        88
    } else {
        b
    }

normalize_board : Str, Str -> Str
normalize_board = |text, fallback| {
    bytes = List.map(Str.to_utf8(text), normalize_piece)
    valid = List.fold(bytes, Bool.True, |acc, byte|
        acc and (byte == empty_cell or byte == 111 or byte == 79 or byte == 120 or byte == 88))
    if List.len(bytes) == 64 and valid {
        match Str.from_utf8(bytes) {
            Ok(clean) => clean
            Err(_) => fallback
        }
    } else {
        fallback
    }
}

## A restored board must be exactly 64 cells of board bytes; anything
## else falls back to the opening position.
board_field = |event| normalize_board(string_field(event, "board"), start_board)

## A restored seat keeps its participant and a sanitized name; an open
## seat stays open whatever name the text carries.
restored_seat = |event, pid_key, name_key| {
    pid = num_field(event, pid_key, 0)
    if pid == 0 { open_seat } else { { pid: pid, name: sanitize(string_field(event, name_key)) } }
}

## Preserve valid UTF-8 names while stripping control characters (including ESC).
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
    Err(_) => crash "checkers attempted to encode an invalid or oversized JSON value"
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
        Err(_) => { from: 0, landings: [], captured: [] }
    }

expect Str.count_utf8_bytes(start_board) == 64
expect count_side(start_board, "red") == 12 and count_side(start_board, "black") == 12
expect init(0).phase == "playing" and init(0).cursor == 40

# The opening position gives each side the standard seven moves.
expect List.len(legal_moves(start_board, "red")) == 7
expect List.len(legal_moves(start_board, "black")) == 7

# Cursor movement clamps at the board edges.
expect apply_key(init(0), Left).cursor == 40
expect apply_key(init(0), Down).cursor == 48

# A host tick is not a subscription this game holds; it changes nothing.
expect update(init(0), 0, "{\"cap\":\"time.tick\",\"interval\":1000,\"now\":1}") == init(0)

# --- forced capture ------------------------------------------------------------

forced_board = board_from_rows([
    "........",
    "........",
    "....x...",
    "...o....",
    "........",
    "........",
    "........",
    "........",
])

forced_moves = legal_moves(forced_board, "red")
forced_move = first_or_empty(forced_moves)
forced_after = apply_move(forced_board, forced_move)

# The jump exists, so it is the only legal move (captures are forced).
expect List.len(forced_moves) == 1
expect forced_move.landings == [13] and forced_move.captured == [20]
expect cell_at(forced_after, 13) == 111 and cell_at(forced_after, 27) == empty_cell
expect count_side(forced_after, "black") == 0

# --- multi-jump ------------------------------------------------------------------

double_board = board_from_rows([
    "........",
    "........",
    "....x...",
    "........",
    "....x...",
    ".....o..",
    "........",
    "........",
])

double_moves = legal_moves(double_board, "red")
double_move = first_or_empty(double_moves)
double_after = apply_move(double_board, double_move)

expect List.len(double_moves) == 1
expect double_move.landings == [27, 13] and double_move.captured == [36, 20]
expect cell_at(double_after, 13) == 111 and count_side(double_after, "black") == 0

# The same chain driven through the cursor: the first confirm jumps
# once and locks the chain; the second completes it and wins.
chain_start = { ..init(1), board: double_board, cursor: 27, selected: 1, sel: 45 }
chain_mid = confirm(chain_start)
chain_done = confirm({ ..chain_mid, cursor: 13 })

expect chain_mid.chain == 1 and chain_mid.sel == 27
expect cell_at(chain_mid.board, 36) == empty_cell and cell_at(chain_mid.board, 20) == 120
expect chain_done.phase == "won" and count_side(chain_done.board, "black") == 0

# Capturing the last black piece through the cursor wins the game.
win_model = { ..init(1), board: forced_board, cursor: 13, selected: 1, sel: 27 }
won_game = confirm(win_model)

expect won_game.phase == "won" and cell_at(won_game.board, 13) == 111

# --- crowning and kings ------------------------------------------------------------

king_board = board_from_rows([
    "........",
    "..o.....",
    "........",
    "........",
    "........",
    "........",
    "........",
    "......x.",
])

kinged = apply_move(king_board, { from: 10, landings: [1], captured: [] })

expect cell_at(kinged, 1) == 79

king_back_board = board_from_rows([
    "........",
    "........",
    "........",
    "...O....",
    "........",
    "........",
    "........",
    "........",
])

# A king steps backward as well as forward.
expect List.any(legal_moves(king_back_board, "red"), |move| move.landings == [34])

# Coordinate forced capture + SetBoard crowning oracle
coord_cap = update(update(update(init(0), 1, "a3b4"), 2, "d6c5"), 1, "b4d6")
coord_refused = update(update(update(init(0), 1, "a3b4"), 2, "d6c5"), 1, "c3d4")

expect coord_cap.plies == 3 and count_side(coord_cap.board, "black") == 11
expect coord_refused.plies == 2 and coord_refused.turn == "red"

# --- the weak AI -------------------------------------------------------------------

ai_board = board_from_rows([
    "........",
    "........",
    "....x...",
    ".....o..",
    "........",
    "........",
    "........",
    "........",
])

ai_pick_black = ai_choose(ai_board, 1, "black")

# Forced to capture, the AI captures.
expect ai_pick_black.move.captured == [29]
expect count_side(apply_move(ai_board, ai_pick_black.move), "red") == 0

ai_open = ai_choose(start_board, 7, "black")

# Whatever the jitter or the blunder draw picks, it is a legal move.
expect List.any(legal_moves(start_board, "black"), |move| move == ai_open.move)

# --- a full opening exchange through the keys ---------------------------------------

picked = apply_key(init(0), Enter)
opened = List.fold([Enter, Up, Right, Enter], init(0), apply_key)

expect picked.selected == 1
expect confirm(picked).selected == 0
expect opened.plies == 2 and opened.phase == "playing"
expect cell_at(opened.board, 33) == 111 and cell_at(opened.board, 40) == empty_cell
expect count_side(opened.board, "red") == 12 and count_side(opened.board, "black") == 12

# --- snapshot round-trip --------------------------------------------------------------

mid_game = { ..init(12345), board: double_board, cursor: 13, selected: 1, sel: 27, chain: 1, plies: 9 }

expect restore(snapshot(mid_game)) == mid_game
expect restore("not json at all") == init(0)

# --- seats and turns (slice 3 of #14862) ----------------------------------------------

joined_event : U64, Str -> Str
joined_event = |pid, name| "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":${pid.to_str()},\"name\":\"${name}\"}}"

left_event : U64 -> Str
left_event = |pid| "{\"cap\":\"players\",\"event\":\"left\",\"participant\":{\"id\":${pid.to_str()},\"name\":\"x\"}}"

lobby = update(update(init(0), 0, joined_event(7, "ann")), 0, joined_event(9, "bo"))
red_seated = update(init(0), 0, joined_event(7, "ann"))
both_seated = lobby

expect List.len(lobby.roster) == 2 and lobby.red == { pid: 7, name: "ann" } and lobby.black == { pid: 9, name: "bo" }
expect red_seated.red == { pid: 7, name: "ann" } and red_seated.black.pid == 0
expect both_seated.black == { pid: 9, name: "bo" } and both_seated.board == start_board and both_seated.turn == "red"

# Out of turn, a watcher, the host and a forged presence event from a
# participant all change nothing.
expect update(both_seated, 9, " ") == both_seated
expect update(both_seated, 9, "w") == both_seated
expect update(both_seated, 11, " wd ") == both_seated
expect update(both_seated, 0, " wd ") == both_seated
expect update(both_seated, 9, left_event(7)) == both_seated

# Red moves 40 to 33; with black seated the AI does not reply, and the
# rest of red's event cannot move for black.
red_moved = update(both_seated, 7, " wd ")
red_moved_extra = update(both_seated, 7, " wd ww sd ")

expect red_moved.turn == "black" and red_moved.plies == 1
expect cell_at(red_moved.board, 33) == 111 and cell_at(red_moved.board, 40) == empty_cell
expect red_moved_extra == red_moved
expect update(red_moved, 7, " ") == red_moved

# Black answers 17 to 26 and the turn comes back to red.
black_moved = update(red_moved, 9, "ww sd ")

expect black_moved.turn == "red" and black_moved.plies == 2
expect cell_at(black_moved.board, 26) == 120 and cell_at(black_moved.board, 17) == empty_cell

# A third participant still only watches once both seats are held.
expect update(black_moved, 11, "a") == black_moved

# Black leaves on red's move: the seat opens and the board says so;
# nothing moves until red does, then the AI answers for black.
black_gone = update(black_moved, 0, left_event(9))

expect black_gone.black == open_seat and black_gone.board == black_moved.board
expect black_gone.note == "black left: AI plays black" and List.len(black_gone.roster) == 1

# Red leaves on red's move with black still seated: the AI moves for
# red at once and the turn passes to black.
red_gone = update(black_moved, 0, left_event(7))

expect red_gone.red == open_seat and red_gone.turn == "black" and red_gone.plies == 3

# A returning player takes the open seat on join.
red_back = update(red_gone, 0, joined_event(12, "cy"))

expect red_back.red == { pid: 12, name: "cy" } and red_back.turn == "black"

# One player alone gets the single-player game: the AI answers at once.
solo = update(update(init(0), 7, "a"), 7, " wd ")

expect solo.turn == "red" and solo.plies == 2 and solo.black.pid == 0

# Records name the side to move and who plays each side.
expect Str.contains(records(both_seated), "\"red_player\":\"ann\"") and Str.contains(records(both_seated), "\"black_player\":\"bo\"")
expect Str.contains(records(solo), "\"black_player\":\"AI\"")

# The board is a record too, so every participant can check it.
expect Str.contains(records(both_seated), "\"board\":\"${start_board}\"")

# Seats survive a snapshot; the roster is rebuilt from presence.
expect restore(snapshot(black_moved)) == { ..black_moved, roster: [] }
expect restore(snapshot({ ..both_seated, red: { pid: 7, name: "a\"b" } })).red == { pid: 7, name: "ab" }

# Oracle: legal opening squares from the known positions above.
expect tap_choices(picked) == [33]

expect {
    typed = update(red_seated, 7, "a3b4")
    typed.plies == 2 and typed.turn == "red" and typed.black.pid == 0
}
expect {
    typed = update(both_seated, 7, "a3b4")
    typed.plies == 1 and typed.turn == "black" and typed.black.pid == 9
}

# --- difficulty, hint, score -----------------------------------------------------

# Easy is the default, and easy picks exactly what the old AI picked,
# blunder draw, jitter and RNG consumption included.
expect init(0).difficulty == "easy"
expect ai_choose_at(start_board, 7, "black", "easy") == ai_choose(start_board, 7, "black")

# The word commands switch difficulty without moving anything: the
# WASD letters inside "hard" never reach the cursor.
hard_game = update(red_seated, 7, "hard")

expect hard_game.difficulty == "hard" and hard_game.note == "difficulty: hard"
expect hard_game.board == start_board and hard_game.cursor == red_seated.cursor and hard_game.plies == 0
expect update(hard_game, 7, "medium").difficulty == "medium"
expect update(hard_game, 7, "easy").difficulty == "easy"
expect update(both_seated, 11, "hard") == both_seated

# Difficulty survives a reset and a snapshot; a snapshot from before
# difficulties existed restores at easy.
expect update(hard_game, 7, "reset").difficulty == "hard"
expect restore(snapshot(hard_game)) == { ..hard_game, roster: [], note: "" }
expect restore("{\"board\":\"${start_board}\"}").difficulty == "easy"

# A medium AI still answers a solo player's move at once.
medium_game = update(update(red_seated, 7, "medium"), 7, "a3b4")

expect medium_game.difficulty == "medium" and medium_game.plies == 2 and medium_game.turn == "red"

# Black to move can step to 26, where the red man on 33 recaptures
# it, or to 28, where nothing can. Easy scores both steps alike;
# medium and hard price the recapture reply and step to safety.
hang_board = board_from_rows([
    "........",
    "........",
    "...x....",
    "........",
    ".o......",
    "........",
    "........",
    "........",
])

expect ai_choose_at(hang_board, 1, "black", "medium").move.landings == [28]
expect ai_choose_at(hang_board, 1, "black", "hard").move.landings == [28]

# Medium/hard are deterministic: no random draw, RNG untouched.
expect ai_choose_at(hang_board, 999, "black", "medium") == { move: ai_choose_at(hang_board, 1, "black", "medium").move, rng: 999 }

# Hint suggests a legal move and changes nothing but the note. At
# easy every opening step scores alike, so the first one is named.
hinted = update(red_seated, 7, "hint")

expect hinted.note == "hint: a3-b4"
expect hinted.board == red_seated.board and hinted.plies == red_seated.plies
expect hinted.turn == red_seated.turn and hinted.cursor == red_seated.cursor and hinted.selected == 0
expect update(both_seated, 9, "hint") == both_seated
expect Str.contains(update(hard_game, 7, "hint").note, "hint: ")

# Live score: material plus 100 per capture. Both sides start at
# 1200; a capture swings the capturer up and the captured side down.
expect score_for(init(0), "red") == 1200 and score_for(init(0), "black") == 1200
expect won_game.red_captures == 1 and score_for(won_game, "red") == 200 and score_for(won_game, "black") == 0
expect coord_cap.red_captures == 1 and score_for(coord_cap, "red") == 1300 and score_for(coord_cap, "black") == 1100
expect chain_done.red_captures == 2 and score_for(chain_done, "red") == 300

# The AI's captures are credited too, at any difficulty.
ai_captured = ai_turn({ ..init(1), board: ai_board, turn: "black", difficulty: "medium" })

expect ai_captured.black_captures == 1 and score_for(ai_captured, "black") == 200 and ai_captured.phase == "lost"

# Records carry the difficulty and the live score.
expect Str.contains(records(hard_game), "\"difficulty\":\"hard\"")
expect Str.contains(records(coord_cap), "\"red_score\":1300") and Str.contains(records(coord_cap), "\"black_captures\":0")

# --- arcade campaign (lane ZU) ---------------------------------------------------
#
# Buttons are verbatim and state-aware: cursor letters that would
# move, enter while effective, hint while hints remain, difficulty
# before the first ply, reset; next/reset once finished.
expect buttons(init(0)) == ["w", "s", "d", "enter", "hint", "easy", "medium", "hard", "reset"]
expect buttons(solo) == ["w", "a", "s", "d", "enter", "hint", "reset"]
expect Str.contains(view(init(0)), "Buttons: w s d enter hint easy medium hard reset")
expect Str.contains(view(init(0)), "GOAL:") and Str.contains(view(init(0)), "DANGER:")
expect Str.contains(view(init(0)), "SCORE: red 1200 black 1200") and Str.contains(view(init(0)), "GRADE: D provisional")
expect update(red_seated, 7, "enter").selected == 1
expect Str.starts_with(update({ ..red_seated, cursor: 0 }, 7, "enter").note, "ERROR")

# Junk, extra arguments and invalid commands are loud ERRORs with
# zero state change beyond the note; watchers stay silent and junk
# claims no seat.
expect {
    junk = update(red_seated, 7, "hint now")
    junk.board == red_seated.board and junk.plies == 0 and junk.hints == 0 and Str.starts_with(junk.note, "ERROR") and
        Str.starts_with(update(red_seated, 7, "undo").note, "ERROR") and
        Str.starts_with(update(red_seated, 7, "a3b4 extra").note, "ERROR") and
        Str.starts_with(update(red_seated, 7, "next").note, "ERROR") and
        update(both_seated, 11, "junk") == both_seated and
        update(init(0), 7, "junk").red.pid == 0 and Str.starts_with(update(init(0), 7, "junk").note, "ERROR")
}
expect {
    illegal = update(red_seated, 7, "a3a4")
    illegal.plies == 0 and illegal.board == start_board and Str.starts_with(illegal.note, "ERROR")
}

# Difficulty locks after the first ply, so it cannot be lowered to
# steal a win or raised to lower par at the end.
expect {
    locked = update(solo, 7, "hard")
    locked.difficulty == "easy" and locked.board == solo.board and Str.starts_with(locked.note, "ERROR")
}

# Hint is capped at three and each hint is grade debt.
expect {
    hinted3 = update(update(update(red_seated, 7, "hint"), 7, "hint"), 7, "hint")
    hinted4 = update(hinted3, 7, "hint")
    hinted3.hints == 3 and grade_debt(hinted3) == 150 and grade(hinted3) == "E" and
        hinted4.hints == 3 and hinted4.board == hinted3.board and Str.starts_with(hinted4.note, "ERROR") and
        buttons(hinted3) == ["w", "s", "d", "enter", "easy", "medium", "hard", "reset"]
}

# Reset before any ply keeps the seed; mid-game reset forfeits with
# debt carried into the next game, which round-trips its snapshot.
expect update(hard_game, 7, "reset").rng == hard_game.rng and update(hard_game, 7, "reset").forfeits == 0
expect {
    forfeited = update(solo, 7, "reset")
    forfeited.forfeits == 1 and forfeited.games == 1 and forfeited.plies == 0 and forfeited.board == start_board and
        Str.contains(forfeited.note, "forfeit") and grade_debt(forfeited) == 100 and forfeited.rng != solo.rng and
        restore(snapshot(forfeited)) == { ..forfeited, roster: [], note: "" }
}

# Win played to completion by coordinate command: the last capture
# wins at par, grades C, and next escalates level and difficulty on
# a fresh seed.
expect {
    endgame = { ..init(1), board: forced_board, red: { pid: 7, name: "ann" } }
    won = update(endgame, 7, "d5f7")
    nxt = update(won, 7, "next")
    won.phase == "won" and grade(won) == "C" and buttons(won) == ["next", "reset"] and
        Str.contains(view(won), "GRADE: C final") and nxt.phase == "playing" and nxt.level == 2 and
        nxt.difficulty == "medium" and nxt.games == 1 and nxt.board == start_board and nxt.rng != won.rng and
        restore(snapshot(nxt)) == { ..nxt, roster: [], note: "" }
}

# Loss played to completion: black captures the last red piece,
# grades E, and next eases level and difficulty.
expect {
    endgame = { ..init(1), board: ai_board, turn: "black", level: 3, games: 2, difficulty: "hard", red: { pid: 7, name: "ann" }, black: { pid: 9, name: "bo" } }
    lost = update(endgame, 9, "e6g4")
    nxt = update(lost, 7, "next")
    lost.phase == "lost" and grade(lost) == "E" and buttons(lost) == ["next", "reset"] and
        nxt.level == 2 and nxt.difficulty == "medium" and nxt.games == 3 and nxt.board == start_board
}

# At 200 plies an undecided game is adjudicated: equal scores draw,
# and next eases (level 1 and easy are already the floor).
expect {
    capped = update({ ..both_seated, plies: 199 }, 7, "a3b4")
    nxt = update(capped, 7, "next")
    capped.phase == "draw" and capped.plies == 200 and buttons(capped) == ["next", "reset"] and
        Str.contains(records(capped), "\"outcome\":\"draw\"") and nxt.games == 1 and nxt.level == 1 and nxt.difficulty == "easy"
}

# SetBoard is host-only: a participant cannot forge a winning board,
# the host still can set one up.
expect {
    forged = update(red_seated, 7, "{\"kind\":\"SetBoard\",\"board\":\"${forced_board}\"}")
    host_set = update(init(0), 0, "{\"kind\":\"SetBoard\",\"board\":\"${forced_board}\"}")
    forged.board == start_board and Str.starts_with(forged.note, "ERROR") and host_set.board == forced_board
}

# Legacy snapshots: a default-campaign snapshot is byte-identical to
# the old form, and forged campaign/capture/phase fields beyond
# reachable bounds are rejected to a fresh game.
expect snapshot(init(0)) == "{\"phase\":\"playing\",\"board\":\"${start_board}\",\"cursor\":40,\"selected\":0,\"sel\":0,\"chain\":0,\"rng\":2685821657736338717,\"plies\":0,\"red_captures\":0,\"black_captures\":0,\"turn\":\"red\",\"difficulty\":\"easy\",\"red_pid\":0,\"red_name\":\"\",\"black_pid\":0,\"black_name\":\"\"}"
expect restore("{\"board\":\"${start_board}\",\"level\":9,\"games\":0}") == init(0)
expect restore("{\"board\":\"${start_board}\",\"hints\":99}") == init(0)
expect restore("{\"board\":\"${start_board}\",\"red_captures\":99}") == init(0)
expect restore("{\"board\":\"${start_board}\",\"phase\":\"won\"}") == init(0)
expect restore("{\"board\":\"${start_board}\",\"red_pid\":7,\"black_pid\":7}").black == open_seat
expect Str.contains(records(init(0)), "\"level\":1") and Str.contains(records(init(0)), "\"par\":1200") and Str.contains(records(init(0)), "\"grade\":\"none\"")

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

# Replay reaches the same forced capture as the ordinary coordinate game.
expect {
    offline = init(18446744073709551615)
    first = update(offline, 1, "a3b4")
    second = update(first, 2, "d6c5")
    jumped = update(second, 1, "b4d6")
    loaded = restore(snapshot(jumped))
    update(offline, 0, "{\"kind\":\"SetBoard\",\"board\":\"${forced_board}\"}") == offline
    and loaded.red.pid == 1 and loaded.black.pid == 2
    and loaded.plies == 3 and loaded.turn == "black" and loaded.board == coord_cap.board
    and loaded.red_captures == 1 and count_side(loaded.board, "black") == 11
    and snapshot(loaded) == snapshot(jumped) and wants(loaded) == wants(offline)
    and update(loaded, 0, left_event(2)) == loaded
    and wants(update(loaded, 2, "reset")) == wants(offline)
    and wants(restart({ ..loaded, phase: "won" })) == wants(offline)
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

# Dynamic Cohort: selecting difficulty updates emitted board_variant and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}
