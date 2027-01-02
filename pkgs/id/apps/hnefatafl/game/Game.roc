import lib.RocNum
import lib.RocJson
import primitives.Cohort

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
# hands the defenders to a greedy CPU ("cpu attackers" hands it the
# attackers, who move first; "cpu off" returns to hotseat) but the CPU
# side is locked once the first move is played, so nobody can hand the
# CPU a losing side mid-game. "hint" and "undo" are capped per game and
# cost grade points (undoing a loss counts too), "resign" concedes,
# "next" starts a rematch with the CPU side swapped and the level raised
# after a human win or eased after a loss, and "reset" restarts keeping
# the CPU side, level and win/loss record. Threefold repetition (or 200
# plies) is a draw. Input is canonicalised (case, spacing, brackets and
# aliases) and every rejection explains itself in the notice. The view
# carries GOAL, DANGER and grade lines and a declared, state-aware
# "Buttons:" row whose labels work typed verbatim, brackets and all.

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
    difficulty : Str,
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
    # How the game ended: "", "escape", "capture", "no-move", "resign",
    # "draw-repetition" or "draw-limit".
    ending : Str,
    # CPU strength / handicap level, 1 to 5; hint and undo budgets shrink
    # as it rises. Raised by "next" after a human win, eased after a loss.
    level : U64,
    hints_used : U64,
    undos_used : U64,
    # Human record against the CPU, kept across reset and next.
    wins : U64,
    losses : U64,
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
    difficulty: "normal",
    board: opening_board,
    seed,
    turn: "attackers",
    phase: "playing",
    winner: "",
    plies: 0,
    cpu: "",
    history: "",
    notice: "",
    ending: "",
    level: 1,
    hints_used: 0,
    undos_used: 0,
    wins: 0,
    losses: 0,
}

help_text : Str
help_text = "GOAL: attackers surround and capture the king; defenders bring the king to a corner. Commands: cpu (CPU plays defenders), cpu attackers, cpu off (CPU side locked after move one), hint (capped, -15 grade pts), undo (capped, -25 grade pts), resign, next (rematch after the game, level up after a win, eased after a loss), reset (keep setup), help; move like f10 e10. Aliases: u, h, ?, restart, rematch, concede, hotseat."

## Hint and undo budget for a level: scarcer as the CPU gets stronger.
budget_for : U64 -> U64
budget_for = |level| if level >= 4 { 1 } else if level == 3 { 2 } else { 3 }

## Canonical input: lower-cased, whitespace collapsed and trimmed, one
## pair of surrounding brackets stripped (so a Buttons label typed
## verbatim works), then aliases folded to the canonical command. Moves
## and JSON pass through the same folding; both are case-insensitive.
canonical : Str -> Str
canonical = |event| {
    lowered = List.map(Str.to_utf8(event), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    squeezed = List.fold(lowered, { out: [], space: Bool.False }, |state, b|
        if b == 32 or b == 9 or b == 10 or b == 13 {
            if List.len(state.out) == 0 { state } else { { ..state, space: Bool.True } }
        } else if state.space {
            { out: List.append(List.append(state.out, 32), b), space: Bool.False }
        } else {
            { out: List.append(state.out, b), space: Bool.False }
        })
    bytes = squeezed.out
    unbracketed =
        if List.len(bytes) >= 2 and List.get(bytes, 0) == Ok(91) and List.get(bytes, List.len(bytes) - 1) == Ok(93) {
            List.sublist(bytes, { start: 1, len: List.len(bytes) - 2 })
        } else {
            bytes
        }
    text = bytes_to_str(unbracketed, "")
    if text == "u" {
        "undo"
    } else if text == "h" or text == "?" {
        "help"
    } else if text == "restart" or text == "new game" {
        "reset"
    } else if text == "rematch" or text == "again" {
        "next"
    } else if text == "concede" or text == "forfeit" {
        "resign"
    } else if text == "tip" {
        "hint"
    } else if text == "cpu a" or text == "cpu attack" or text == "cpu attacker" {
        "cpu attackers"
    } else if text == "cpu d" or text == "cpu defend" or text == "cpu defender" {
        "cpu defenders"
    } else if text == "cpu none" or text == "hotseat" {
        "cpu off"
    } else {
        text
    }
}

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(parts) =>
            if parts.before == "difficulty" or parts.before == "DIFFICULTY" or parts.before == "Difficulty" {
                match Cohort.parse_difficulty(parts.after) {
                    Ok(d) => if d == "easy" or d == "normal" or d == "hard" { Ok(d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    match id_parse_diff_cmd(ev) {
        Ok(d) => { ..m, difficulty: d, notice: "Difficulty: ${d}" }
        Err(_) => {
            next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and next.difficulty == "normal" {
                { ..next, difficulty: m.difficulty }
            } else {
                next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, event| {
    cmd = canonical(event)
    if cmd == "reset" {
        reset_model(model)
    } else if cmd == "cpu" {
        set_cpu(model, if model.cpu == "defenders" { "" } else { "defenders" })
    } else if cmd == "cpu attackers" {
        set_cpu(model, "attackers")
    } else if cmd == "cpu defenders" {
        set_cpu(model, "defenders")
    } else if cmd == "cpu off" {
        set_cpu(model, "")
    } else if cmd == "undo" {
        undo_model(model)
    } else if cmd == "next" {
        next_model(model)
    } else if cmd == "hint" {
        hint_model(model)
    } else if cmd == "resign" {
        resign_model(model)
    } else if cmd == "help" {
        { ..model, notice: help_text }
    } else if model.phase != "playing" {
        { ..model, notice: "Game over: type next for a rematch, undo to take back the end, reset, or help." }
    } else if model.cpu != "" and model.turn == model.cpu {
        # A restored snapshot can leave the CPU to move; it moves now.
        cpu_turn(model)
    } else if cmd == "move" {
        { ..model, notice: "Type a move as two squares, like f10 e10, or type hint." }
    } else {
        moved = attempt_move(model, cmd)
        if moved.plies == model.plies {
            moved
        } else {
            cpu_turn(moved)
        }
    }
}

attempt_move : Model, Str -> Model
attempt_move = |model, cmd| {
    typed = parse_move(cmd)
    if typed.ok {
        if legal_move(model, typed.from, typed.to) {
            move_piece(model, typed.from, typed.to)
        } else {
            { ..model, notice: "Illegal move ${square_name(typed.from)} ${square_name(typed.to)}: ${illegal_reason(model, typed.from, typed.to)} Type hint or help." }
        }
    } else if List.get(Str.to_utf8(cmd), 0) == Ok(123) {
        match RocJson.decode(cmd) {
            Err(_) => { ..model, notice: "Malformed JSON move: send {\"kind\":\"move\",\"from\":16,\"to\":15} or type f10 e10." }
            Ok(command) =>
                if RocJson.get_string_or(command, "kind", "") != "move" {
                    { ..model, notice: "Unknown JSON command: only {\"kind\":\"move\",\"from\":i,\"to\":j} moves a piece." }
                } else {
                    from = number_field(command, "from")
                    to = number_field(command, "to")
                    if legal_move(model, from, to) {
                        move_piece(model, from, to)
                    } else {
                        { ..model, notice: "Illegal move: ${illegal_reason(model, from, to)} Type hint or help." }
                    }
                }
        }
    } else {
        shown = if List.len(Str.to_utf8(cmd)) <= 40 { cmd } else { "..." }
        { ..model, notice: "Unknown command '${shown}'. Type help, hint, or a move like f10 e10." }
    }
}

## Why a move is illegal, for the rejection notice.
illegal_reason : Model, U64, U64 -> Str
illegal_reason = |model, from, to|
    if from >= board_cells or to >= board_cells {
        "that square is off the board (files a to k, ranks 1 to 11)."
    } else if from == to {
        "a piece must move to a different square."
    } else if cell_at(model.board, from) == empty_cell {
        "there is no piece on ${square_name(from)}."
    } else if !belongs_to_turn(cell_at(model.board, from), model.turn) {
        "the piece on ${square_name(from)} is not ${model.turn}'s to move; it is ${model.turn} to move."
    } else if cell_at(model.board, to) != empty_cell {
        "${square_name(to)} is already occupied."
    } else if !is_king(cell_at(model.board, from)) and (is_corner(to) or to == throne_index) {
        "only the king may stop on the throne or a corner."
    } else if from // board_size != to // board_size and from % board_size != to % board_size {
        "pieces move like rooks, along a row or a column."
    } else {
        "the path to ${square_name(to)} is blocked."
    }

## A capped, costly hint: the greedy best move for the side to move.
hint_model : Model -> Model
hint_model = |model|
    if model.phase != "playing" {
        { ..model, notice: "No hints after the game: type next for a rematch, undo, or reset." }
    } else if model.cpu != "" and model.turn == model.cpu {
        { ..model, notice: "It is the CPU's move: type move and it will play." }
    } else if model.hints_used >= budget_for(model.level) {
        { ..model, notice: "No hints left this game (${budget_for(model.level).to_str()} at level ${model.level.to_str()})." }
    } else {
        choice = choose_cpu_move(model)
        if choice.ok {
            used = model.hints_used + 1
            { ..model, hints_used: used, notice: "Hint ${used.to_str()}/${budget_for(model.level).to_str()} (-15 grade pts): try ${square_name(choice.from)} ${square_name(choice.to)}." }
        } else {
            { ..model, notice: "No legal move to hint at." }
        }
    }

## Concede: against the CPU the human loses; in hotseat the side to
## move loses. Counts in the record, and next eases the level.
resign_model : Model -> Model
resign_model = |model|
    if model.phase != "playing" {
        { ..model, notice: "The game is already finished: type next for a rematch, undo, or reset." }
    } else {
        winner = if model.cpu != "" { model.cpu } else { other_turn(model.turn) }
        {
            ..model,
            phase: "finished",
            winner,
            ending: "resign",
            turn: other_turn(winner),
            losses: if model.cpu != "" { model.losses + 1 } else { model.losses },
            notice: "Resigned: the ${winner} win. Type next for a rematch (level eased), undo, or reset.",
        }
    }

## A fresh board keeping the setup: CPU side, level and the win/loss
## record survive; hints and undos refill. The CPU moves at once if it
## attacks. The seed is kept, so a reset replays the same CPU line.
reset_model : Model -> Model
reset_model = |model| {
    abandoned = model.cpu != "" and model.phase == "playing" and model.plies > 0
    losses = if abandoned { model.losses + 1 } else { model.losses }
    cpu_turn({
        ..init(model.seed),
        cpu: model.cpu,
        level: model.level,
        wins: model.wins,
        losses,
        notice: "Reset: fresh board, setup preserved (level ${model.level.to_str()}, record ${model.wins.to_str()}W-${losses.to_str()}L).${if abandoned { " Abandoned game counted as a loss." } else { "" }}",
    })
}

## Hand a side to the CPU (or "" for hotseat) before the first move; it
## moves at once if the side it now plays is to move, so "cpu attackers"
## opens the game. Once a move is played the CPU side is locked, so a
## losing side cannot be handed to (or taken from) the CPU mid-game.
set_cpu : Model, Str -> Model
set_cpu = |model, cpu|
    if cpu == model.cpu {
        { ..model, notice: if cpu == "" { "Already hotseat: two players, no CPU." } else { "The CPU already plays ${cpu}." } }
    } else if model.plies > 0 {
        { ..model, notice: "CPU side is locked once the game starts: finish, resign, or reset to change it." }
    } else {
        cpu_turn({
            ..model,
            cpu,
            notice: if cpu == "" { "CPU off: two players, hotseat." } else { "CPU plays ${cpu} at level ${model.level.to_str()}." },
        })
    }

## Take back the last ply, or the last round (both plies) against the
## CPU, landing back on the human's turn; a finished game reopens.
## Capped per game and costly: undoing a loss counts the same, and the
## win/loss record is wound back so a re-finish cannot double-count.
undo_model : Model -> Model
undo_model = |model| {
    boards = List.len(Str.to_utf8(model.history)) // board_cells
    steps = if model.cpu == "" or model.turn == model.cpu { 1 } else { 2 }
    if boards < steps {
        { ..model, notice: "Nothing to undo." }
    } else if model.undos_used >= budget_for(model.level) {
        { ..model, notice: "No undos left this game (${budget_for(model.level).to_str()} at level ${model.level.to_str()})." }
    } else {
        bytes = Str.to_utf8(model.history)
        keep = List.len(bytes) - steps * board_cells
        used = model.undos_used + 1
        reopened = model.phase == "finished" and model.cpu != ""
        {
            ..model,
            board: bytes_to_str(List.sublist(bytes, { start: keep, len: board_cells }), model.board),
            history: bytes_to_str(List.sublist(bytes, { start: 0, len: keep }), ""),
            turn: if steps == 1 { other_turn(model.turn) } else { model.turn },
            phase: "playing",
            winner: "",
            ending: "",
            plies: if model.plies >= steps { model.plies - steps } else { 0 },
            undos_used: used,
            wins: if reopened and model.winner != model.cpu and model.winner != "draw" and model.wins > 0 { model.wins - 1 } else { model.wins },
            losses: if reopened and model.winner == model.cpu and model.losses > 0 { model.losses - 1 } else { model.losses },
            notice: "Undone ${used.to_str()}/${budget_for(model.level).to_str()} (-25 grade pts).",
        }
    }
}

## After the game, a rematch with the CPU side swapped (a fresh board in
## hotseat), a fresh seed so the CPU line differs, and the level raised
## after a human win or eased after a loss (stronger CPU, scarcer hints
## and undos); before the finish, just a notice.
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
        level =
            if model.cpu != "" and model.winner != model.cpu and model.winner != "draw" {
                if model.level >= 5 { 5 } else { model.level + 1 }
            } else if model.cpu != "" and model.winner == model.cpu {
                if model.level <= 1 { 1 } else { model.level - 1 }
            } else {
                model.level
            }
        seed = if model.seed >= 1000000000 { 1 } else { model.seed + 1 }
        cpu_turn({
            ..init(seed),
            cpu,
            level,
            wins: model.wins,
            losses: model.losses,
            notice: if cpu == "" {
                "Rematch: fresh board, hotseat."
            } else if level > model.level {
                "Rematch: CPU plays ${cpu}, level up to ${level.to_str()} (stronger CPU, ${budget_for(level).to_str()} hints/undos)."
            } else if level < model.level {
                "Rematch: CPU plays ${cpu}, level eased to ${level.to_str()} (${budget_for(level).to_str()} hints/undos)."
            } else {
                "Rematch: CPU plays ${cpu} at level ${level.to_str()}."
            },
        })
    }

## A real move: record history, then settle draws (threefold repetition
## of board-plus-turn, or the 200-ply limit) and the human record.
move_piece : Model, U64, U64 -> Model
move_piece = |model, from, to|
    if legal_move(model, from, to) {
        moved = apply_move({ ..model, history: Str.concat(model.history, model.board) }, from, to)
        enemy = if model.turn == "attackers" { defender_cell } else { attacker_cell }
        captured = count_cell(model.board, enemy) > count_cell(moved.board, enemy)
        drawn =
            if moved.phase == "playing" and count_repetitions(moved.board, moved.history, moved.plies) >= 2 {
                { ..moved, phase: "finished", winner: "draw", ending: "draw-repetition" }
            } else if moved.phase == "playing" and moved.plies >= 200 {
                { ..moved, phase: "finished", winner: "draw", ending: "draw-limit" }
            } else {
                moved
            }
        settled = if drawn.phase == "finished" and model.cpu != "" and drawn.winner != "draw" {
            if drawn.winner == model.cpu {
                { ..drawn, losses: drawn.losses + 1 }
            } else {
                { ..drawn, wins: drawn.wins + 1 }
            }
        } else {
            drawn
        }
        {
            ..settled,
            notice: "${model.turn} played ${square_name(from)} ${square_name(to)}.${if captured { " Capture!" } else { "" }}${if settled.winner == "draw" { " Draw: type next for a rematch." } else { "" }}",
        }
    } else {
        model
    }

## Earlier occurrences of this board with the same side to move: the
## history chunk before ply i had the side to move flipped (plies - i)
## times relative to now, so even differences are the same turn.
count_repetitions : Str, Str, U64 -> U64
count_repetitions = |board, history, plies|
    count_repetitions_from(board, Str.to_utf8(history), plies, 0, 0)

count_repetitions_from : Str, List(U8), U64, U64, U64 -> U64
count_repetitions_from = |board, bytes, plies, index, total|
    if index * board_cells >= List.len(bytes) {
        total
    } else {
        chunk = bytes_to_str(List.sublist(bytes, { start: index * board_cells, len: board_cells }), "")
        same = chunk == board and index <= plies and (plies - index) % 2 == 0
        count_repetitions_from(board, bytes, plies, index + 1, if same { total + 1 } else { total })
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
        ending =
            if is_king(piece) and is_corner(to) {
                "escape"
            } else if model.turn == "attackers" and king_captured(board) {
                "capture"
            } else if winner != "" {
                "no-move"
            } else {
                ""
            }
        {
            ..model,
            board,
            turn: next,
            phase: if winner == "" { "playing" } else { "finished" },
            winner,
            ending,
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

manhattan : U64, U64 -> U64
manhattan = |a, b|
    RocNum.abs_diff(a // board_size, b // board_size) + RocNum.abs_diff(a % board_size, b % board_size)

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
        if model.phase != "finished" or model.winner == "draw" {
            0
        } else if model.winner == "defenders" {
            1000
        } else {
            -1000
        }
    material + king + ending
}

## Grade points: the defenders' score less hint and undo penalties.
grade_points : Model -> I64
grade_points = |model|
    score(model) - U64.to_i64_wrap(model.hints_used) * 15 - U64.to_i64_wrap(model.undos_used) * 25

grade_for : Model -> Str
grade_for = |model| {
    points = grade_points(model)
    if points >= 900 {
        "A"
    } else if points >= 200 {
        "B"
    } else if points >= 0 {
        "C"
    } else if points >= -200 {
        "D"
    } else {
        "F"
    }
}

## Greedy one-ply value of a candidate for the side that just moved:
## captures first, then the live score, then the side's own pressure —
## attackers crowd and surround the king, defenders run him to a corner
## while keeping him mobile and clear of attackers. The pressure weights
## grow with the level, so a higher level plays a keener game (level 1
## is the original weighting).
evaluate_candidate : Model, Model -> I64
evaluate_candidate = |before, after| {
    enemy = if before.turn == "attackers" { defender_cell } else { attacker_cell }
    captures = U64.to_i64_wrap(count_cell(before.board, enemy) - count_cell(after.board, enemy)) * 100
    level = U64.to_i64_wrap(before.level)
    if before.turn == "attackers" {
        captures - score(after) +
        U64.to_i64_wrap(adjacent_attackers(after.board)) * (25 + level * 10) +
        U64.to_i64_wrap(attacker_pressure(after.board)) * (4 + level * 2)
    } else {
        captures + score(after) +
        U64.to_i64_wrap(king_progress(after.board)) * (16 + level * 4) +
        U64.to_i64_wrap(king_mobility(after.board)) * (6 + level * 2) -
        U64.to_i64_wrap(adjacent_attackers(after.board)) * (20 + level * 10)
    }
}

CpuChoice : { ok : Bool, from : U64, to : U64, value : I64 }

## Every legal move for the side to move, best greedy value first. Near
## ties are broken by a seed-derived jitter, so the same seed replays
## the same CPU line and a rematch's fresh seed varies it; the jitter is
## scaled below one greedy point, so it never overrides a real gain.
choose_cpu_move : Model -> CpuChoice
choose_cpu_move = |model|
    List.fold(all_indices(model.board), { ok: Bool.False, from: 0, to: 0, value: -1000000 }, |best, from|
        if !belongs_to_turn(cell_at(model.board, from), model.turn) {
            best
        } else {
            List.fold(all_indices(model.board), best, |inner, to|
                if legal_on(model.board, model.turn, from, to) {
                    jitter = U64.to_i64_wrap(((model.seed % 89) * 13 + model.plies * 7 + from * 3 + to * 11) % 16)
                    value = evaluate_candidate(model, apply_move(model, from, to)) * 16 + jitter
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
            moved = move_piece(model, choice.from, choice.to)
            if model.notice == "" {
                moved
            } else {
                { ..moved, notice: "${model.notice} ${moved.notice}" }
            }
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
            "DANGER: the king is one move from a corner and surrounded on three sides!"
        } else if near_corner {
            "DANGER: the king is one move from a corner!"
        } else if surrounded {
            "DANGER: the king is surrounded on three sides!"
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
            if model.winner == "draw" {
                "Draw (${model.ending}): type next for a rematch."
            } else if model.winner == "defenders" and model.ending == "escape" {
                "The king escaped: the defenders win."
            } else {
                "The ${model.winner} win (${model.ending})."
            }
        } else if model.cpu != "" and model.turn == model.cpu {
            "CPU (${model.cpu}) to move: type move"
        } else if model.cpu != "" {
            "your move (${model.turn}), CPU plays ${model.cpu}; move like f10 e10"
        } else {
            "${model.turn} to move, for example f10 e10"
        }
    danger = if danger_text(model) == "" { "DANGER: none right now." } else { danger_text(model) }
    tail = if model.notice == "" { "" } else { "\n${model.notice}" }
    cpu_label = if model.cpu == "" { "off" } else { model.cpu }
    "${Str.join_with(rows, "\n")}\n   abcdefghijk\nGOAL: attackers surround and capture the king; defenders bring the king to a corner.\nturn=${model.turn} phase=${model.phase} cpu=${cpu_label} level=${model.level.to_str()} record=${model.wins.to_str()}W-${model.losses.to_str()}L hints=${model.hints_used.to_str()}/${budget_for(model.level).to_str()} undos=${model.undos_used.to_str()}/${budget_for(model.level).to_str()}\n${status}\nscore (defenders) = ${score(model).to_str()} (material + king progress + king mobility); grade ${grade_for(model)} (${grade_points(model).to_str()} pts after hint/undo penalties)\n${danger}${tail}\nButtons: ${buttons(model)}\ncommands: cpu, cpu attackers, cpu off, hint, undo, resign, next, reset, help"
}

## The declared Buttons row: only actions that work right now, labelled
## with the exact command to type (brackets optional, case ignored).
buttons : Model -> Str
buttons = |model| {
    boards = List.len(Str.to_utf8(model.history)) // board_cells
    steps = if model.cpu == "" or model.turn == model.cpu { 1 } else { 2 }
    undo = if boards >= steps and model.undos_used < budget_for(model.level) { "[undo]" } else { "" }
    hint = if model.hints_used < budget_for(model.level) { "[hint]" } else { "" }
    parts =
        if model.phase == "finished" {
            ["[next]", undo, "[reset]", "[help]"]
        } else if model.cpu != "" and model.turn == model.cpu {
            ["[move]", undo, "[reset]", "[help]"]
        } else if model.plies == 0 and model.cpu == "" {
            ["[cpu]", "[cpu attackers]", hint, "[reset]", "[help]"]
        } else if model.plies == 0 and model.cpu == "defenders" {
            ["[cpu off]", "[cpu attackers]", hint, "[reset]", "[help]"]
        } else if model.plies == 0 {
            ["[cpu off]", "[cpu]", hint, "[reset]", "[help]"]
        } else {
            [hint, undo, "[resign]", "[reset]", "[help]"]
        }
    Str.join_with(List.keep_if(parts, |part| part != ""), " ")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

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
id_raw_records = |model| {
    ar_raw_score = score(model)
    ar_score = if ar_raw_score > 0 { ar_raw_score } else { 0 }
    ar_outcome = if model.phase != "finished" {
        "in_progress"
    } else if model.winner == "draw" {
        "draw"
    } else if model.winner == "attackers" {
        "attackers_wins"
    } else if model.winner == "defenders" {
        "defenders_wins"
    } else {
        "completed"
    }
    ar_eligible = model.hints_used == 0 and model.undos_used == 0
    ar_summary = "Hnefatafl level ${model.level.to_str()} ${ar_outcome} in ${model.plies.to_str()} plies"
    encode_or_crash(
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
            { key: "score", value: RocJson.Number(ar_raw_score.to_str()) },
            { key: "danger", value: RocJson.String(danger_text(model)) },
            { key: "ending", value: RocJson.String(model.ending) },
            { key: "level", value: RocJson.Number(model.level.to_str()) },
            { key: "grade", value: RocJson.String(grade_for(model)) },
            { key: "hints_used", value: RocJson.Number(model.hints_used.to_str()) },
            { key: "undos_used", value: RocJson.Number(model.undos_used.to_str()) },
            { key: "wins", value: RocJson.Number(model.wins.to_str()) },
            { key: "losses", value: RocJson.Number(model.losses.to_str()) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("hnefatafl") },
                    { key: "result_kind", value: RocJson.String("match") },
                    { key: "players", value: RocJson.Array([RocJson.String("attackers"), RocJson.String("defenders")]) },
                    { key: "score", value: RocJson.Number(ar_score.to_str()) },
                    { key: "outcome", value: RocJson.String(ar_outcome) },
                    { key: "leaderboard_eligible", value: RocJson.Bool(ar_eligible) },
                    { key: "level", value: RocJson.Number(model.level.to_str()) },
                    { key: "moves", value: RocJson.Number(model.plies.to_str()) },
                    { key: "wins", value: RocJson.Number(model.wins.to_str()) },
                    { key: "losses", value: RocJson.Number(model.losses.to_str()) },
                    { key: "summary", value: RocJson.String(ar_summary) },
                ]),
            },
        ]),
    )
}

wants : Model -> Str
wants = |_model| "{}"

## Version 1, extended with optional fields (cpu, history, notice, then
## ending, level, hints_used, undos_used, wins, losses): restore reads
## each field with a default, so a snapshot written before those fields
## existed still restores, and an older restore ignores them. Forged
## values are clamped or dropped: counts and special squares must be
## legal, a playing position must not already be decided, the ending
## must match the board, history must hold exactly one board per ply
## (else it is dropped, so undo cannot teleport), and the numeric
## fields are clamped to their real ranges.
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
id_raw_snapshot = |model| encode_or_crash(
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
        { key: "ending", value: RocJson.String(model.ending) },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "hints_used", value: RocJson.Number(model.hints_used.to_str()) },
        { key: "undos_used", value: RocJson.Number(model.undos_used.to_str()) },
        { key: "wins", value: RocJson.Number(model.wins.to_str()) },
        { key: "losses", value: RocJson.Number(model.losses.to_str()) },
    ]),
)

clamp_u64 : U64, U64 -> U64
clamp_u64 = |value, cap| if value > cap { cap } else { value }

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
        Ok(doc) => {
            board = RocJson.get_string_or(doc, "board", "")
            seed = number_field(doc, "seed")
            turn = RocJson.get_string_or(doc, "turn", "")
            phase = RocJson.get_string_or(doc, "phase", "")
            winner = RocJson.get_string_or(doc, "winner", "")
            plies = clamp_u64(number_field(doc, "plies"), 10000)
            cpu_raw = RocJson.get_string_or(doc, "cpu", "")
            cpu = if cpu_raw == "attackers" or cpu_raw == "defenders" { cpu_raw } else { "" }
            history_raw = RocJson.get_string_or(doc, "history", "")
            history = if history_valid(history_raw) and List.len(Str.to_utf8(history_raw)) // board_cells == plies {
                history_raw
            } else {
                ""
            }
            notice_raw = RocJson.get_string_or(doc, "notice", "")
            notice = if List.len(Str.to_utf8(notice_raw)) <= 1024 { notice_raw } else { "" }
            ending = RocJson.get_string_or(doc, "ending", "")
            level_raw = number_field(doc, "level")
            level = if level_raw == 0 { 1 } else { clamp_u64(level_raw, 5) }
            hints_used = clamp_u64(number_field(doc, "hints_used"), 5)
            undos_used = clamp_u64(number_field(doc, "undos_used"), 5)
            wins = clamp_u64(number_field(doc, "wins"), 999)
            losses = clamp_u64(number_field(doc, "losses"), 999)
            escaped = valid_board(board) and is_corner(find_king(board))
            captured = valid_board(board) and king_captured(board)
            playing = phase == "playing" and winner == "" and ending == "" and
                !escaped and !captured and has_any_move(board, turn)
            legacy_finished = ending == "" and (
                (winner == "defenders" and (escaped or !has_any_move(board, "attackers")))
                or (winner == "attackers" and !escaped and (captured or !has_any_move(board, "defenders")))
            )
            named_finished =
                (ending == "escape" and winner == "defenders" and escaped)
                or (ending == "capture" and winner == "attackers" and captured)
                or (ending == "no-move" and (winner == "attackers" or winner == "defenders") and !escaped and !captured and !has_any_move(board, other_turn(winner)))
                or (ending == "resign" and (winner == "attackers" or winner == "defenders") and !escaped and !captured)
                or (ending == "draw-repetition" and winner == "draw" and count_repetitions(board, history, plies) >= 2)
                or (ending == "draw-limit" and winner == "draw" and plies >= 200)
            finished = phase == "finished" and (legacy_finished or named_finished) and
                (winner == "draw" or turn == other_turn(winner))
            if valid_board(board) and (turn == "attackers" or turn == "defenders") and (playing or finished) {
                { difficulty: "normal", board, seed, turn, phase, winner, plies, cpu, history, notice, ending, level, hints_used, undos_used, wins, losses }
            } else {
                init(0)
            }
        }
    }

## A legal position: right cells, one king, no more pieces than the
## opening holds, and only the king on the throne or a corner.
valid_board : Str -> Bool
valid_board = |board| {
    cells = Str.to_utf8(board)
    List.len(cells) == board_cells and
    List.all(cells, |cell|
        cell == empty_cell or cell == attacker_cell or cell == defender_cell or cell == king_cell) and
    count_cell(board, king_cell) == 1 and
    count_cell(board, attacker_cell) <= 24 and
    count_cell(board, defender_cell) <= 12 and
    List.all([0, board_size - 1, board_cells - board_size, board_cells - 1, throne_index], |at|
        cell_at(board, at) == empty_cell or cell_at(board, at) == king_cell)
}

## Undo history: whole legal boards back to back.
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
        chunk = bytes_to_str(List.sublist(bytes, { start: offset, len: board_cells }), "")
        valid_board(chunk) and history_chunks_valid(bytes, offset + board_cells)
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
# Illegal JSON moves leave the board alone and name the reason. The
# blocked case is f10-f3 (16 to 93): a rook move whose path the defender
# on f8 (38) bars. (16 to 26 would be diagonal, a different reason.)
expect {
    wrong_side = update(opening_move, 1, "{\"kind\":\"move\",\"from\":15,\"to\":14}")
    blocked = update(init(7), 1, "{\"kind\":\"move\",\"from\":16,\"to\":93}")
    occupied = update(init(7), 1, "{\"kind\":\"move\",\"from\":3,\"to\":7}")
    wrong_side.board == opening_move.board and wrong_side.plies == 1 and Str.contains(wrong_side.notice, "Illegal move")
    and blocked.board == opening_board and blocked.plies == 0 and Str.contains(blocked.notice, "blocked")
    and occupied.board == opening_board and Str.contains(occupied.notice, "occupied")
}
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

expect {
    corner = update(defender_at_edge, 1, "{\"kind\":\"move\",\"from\":1,\"to\":0}")
    throne = update(defender_at_throne, 1, "{\"kind\":\"move\",\"from\":61,\"to\":60}")
    corner.board == defender_at_edge.board and Str.contains(corner.notice, "only the king")
    and throne.board == defender_at_throne.board and Str.contains(throne.notice, "only the king")
}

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
expect {
    reset = mv(opening_move, "reset")
    garbled = mv(init(7), "f10 f9 f8")
    reset.board == opening_board and reset.plies == 0 and reset.seed == 7 and Str.contains(reset.notice, "setup preserved")
    and garbled.board == opening_board and garbled.plies == 0 and Str.contains(garbled.notice, "Unknown command")
}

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
    and Str.contains(view(open), "The attackers win (capture).")
    and mv(open, "a4 a5").board == open.board and Str.contains(mv(open, "a4 a5").notice, "Game over")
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
    and mv(cpu_defenders_game, "cpu off").cpu == "defenders"
    and Str.contains(mv(cpu_defenders_game, "cpu off").notice, "locked")
    and mv(armed, "cpu off").cpu == ""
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
    and Str.contains(view(init(0)), "Buttons: [cpu] [cpu attackers] [hint] [reset] [help]")
    and Str.contains(view(init(0)), "GOAL: attackers surround")
    and Str.contains(view(init(0)), "DANGER: none")
    and Str.contains(view(init(0)), "grade C")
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

# DANGER: the king a rook-move from a corner, and surrounded on three sides.
expect {
    near = place([{ at: 1, piece: king_cell }, { at: 61, piece: attacker_cell }], "defenders")
    hemmed = place([{ at: 38, piece: king_cell }, { at: 27, piece: attacker_cell }, { at: 37, piece: attacker_cell }, { at: 39, piece: attacker_cell }], "attackers")
    Str.contains(view(near), "DANGER: the king is one move from a corner!")
    and Str.contains(view(hemmed), "DANGER: the king is surrounded on three sides!")
    and danger_text(init(0)) == ""
}

## ---- canonical input, buttons, hint/undo caps, endings, forgery -------------

# Case, spacing, brackets and aliases canonicalise; every rejection
# (unknown, malformed JSON, wrong JSON kind) explains itself.
expect {
    mv(init(7), "  CPU   Attackers ") == mv(init(7), "cpu attackers")
    and mv(init(7), "[cpu attackers]") == mv(init(7), "cpu attackers")
    and mv(opening_move, "[Undo]").board == opening_board
    and mv(opening_move, "u").board == opening_board
    and Str.contains(mv(init(7), "?").notice, "GOAL")
    and mv(opening_move, "restart").board == opening_board
    and Str.contains(mv(init(7), "xyzzy").notice, "Unknown command")
    and Str.contains(mv(init(7), "{bad json").notice, "Malformed JSON")
    and Str.contains(mv(init(7), "{\"kind\":\"dance\"}").notice, "Unknown JSON")
    and Str.contains(mv(opening_move, "cpu").notice, "locked")
    and mv(opening_move, "cpu").cpu == ""
}

# The Buttons row is state-aware: no dead Next/Undo/CPU labels.
expect Str.contains(view(cpu_defenders_game), "Buttons: [hint] [undo] [resign] [reset] [help]")
    and Str.contains(view(king_escapes), "Buttons: [next] [undo] [reset] [help]")
    and Str.contains(records(init(0)), "\"grade\":\"C\"")
    and Str.contains(records(init(0)), "\"level\":1")

# Hints are capped and cost grade points; the budget shrinks at level 3.
expect {
    h1 = mv(init(7), "hint")
    h3 = mv(mv(h1, "[hint]"), "tip")
    h4 = mv(h3, "hint")
    h1.hints_used == 1 and h1.board == opening_board and Str.contains(h1.notice, "Hint 1/3 (-15 grade pts): try")
    and h3.hints_used == 3 and h4.hints_used == 3 and Str.contains(h4.notice, "No hints left")
    and grade_points(h3) == grade_points(init(7)) - 45
    and Str.contains(mv({ ..init(7), level: 3 }, "hint").notice, "Hint 1/2")
}

# Undos are capped too: the fourth take-back is refused, board intact.
expect {
    c1 = mv(mv(init(7), "f10 e10"), "undo")
    c2 = mv(mv(c1, "f10 e10"), "undo")
    after3 = mv(mv(c2, "f10 e10"), "undo")
    fourth = mv(mv(after3, "f10 e10"), "undo")
    after3.undos_used == 3 and after3.board == opening_board
    and fourth.undos_used == 3 and fourth.board != opening_board
    and Str.contains(fourth.notice, "No undos left")
}

# Win to completion by typed move, then the verbatim [next] button. The
# spare attacker sits beside the throne (61), not on it (60): only the
# king may stop there, so a board with an attacker on 60 is illegal and
# restore rightly rejects its snapshot.
expect {
    win = mv(place([{ at: 1, piece: king_cell }, { at: 61, piece: attacker_cell }], "defenders"), "b11 a11")
    win.phase == "finished" and win.winner == "defenders" and win.ending == "escape"
    and Str.contains(view(win), "Buttons: [next]")
    and mv(win, "[next]").board == opening_board and mv(win, "rematch").plies == 0
    and restore(snapshot(win)) == win
}

# Lose to completion: four attackers close on the king, grade F, next works.
expect {
    lose = mv(place([{ at: 38, piece: king_cell }, { at: 27, piece: attacker_cell }, { at: 37, piece: attacker_cell }, { at: 39, piece: attacker_cell }, { at: 52, piece: attacker_cell }], "attackers"), "i7 f7")
    lose.phase == "finished" and lose.winner == "attackers" and lose.ending == "capture"
    and grade_for(lose) == "F" and Str.contains(view(lose), "Buttons: [next]")
    and mv(lose, "next").board == opening_board and restore(snapshot(lose)) == lose
}

# Resign against the CPU records the loss; next swaps the CPU side.
expect {
    resigned = mv(mv(init(7), "cpu"), "concede")
    resigned.phase == "finished" and resigned.winner == "defenders" and resigned.ending == "resign"
    and resigned.losses == 1 and restore(snapshot(resigned)) == resigned
    and mv(resigned, "next").cpu == "attackers"
}

# Beating the CPU records the win, undoing the finish winds it back, and
# next escalates: level 2, CPU side swapped, fresh seed, record kept.
expect {
    siege_cpu = { ..place([{ at: 38, piece: king_cell }, { at: 27, piece: attacker_cell }, { at: 37, piece: attacker_cell }, { at: 39, piece: attacker_cell }, { at: 52, piece: attacker_cell }], "attackers"), cpu: "defenders" }
    won = mv(siege_cpu, "i7 f7")
    undone = mv(won, "undo")
    rematch = mv(won, "next")
    won.wins == 1 and won.winner == "attackers"
    and undone.phase == "playing" and undone.wins == 0 and undone.undos_used == 1
    and rematch.level == 2 and rematch.cpu == "attackers" and rematch.wins == 1 and rematch.seed == 1
    and Str.contains(rematch.notice, "level up to 2")
}

# Reset preserves the setup (CPU side, level, record) but abandoning an
# unfinished CPU game counts as a loss, so it cannot dodge the record.
expect {
    reset = mv({ ..cpu_defenders_game, level: 3, wins: 2, losses: 1 }, "reset")
    reset.cpu == "defenders" and reset.level == 3 and reset.wins == 2 and reset.losses == 2
    and reset.hints_used == 0 and reset.board == opening_board
}

# Threefold repetition is a draw, restores, and next starts over.
expect {
    start = place([{ at: 60, piece: king_cell }, { at: 22, piece: attacker_cell }, { at: 98, piece: defender_cell }], "attackers")
    once = mv(mv(mv(mv(start, "a9 b9"), "k3 j3"), "b9 a9"), "j3 k3")
    twice = mv(mv(mv(mv(once, "a9 b9"), "k3 j3"), "b9 a9"), "j3 k3")
    once.phase == "playing" and once.board == start.board and once.plies == 4
    and twice.phase == "finished" and twice.winner == "draw" and twice.ending == "draw-repetition" and twice.plies == 8
    and restore(snapshot(twice)) == twice and mv(twice, "next").board == opening_board
}

# Forged snapshots are clamped or dropped: teleporting history, illegal
# counts, a defender on a corner, a captured king still "playing", and
# out-of-range numbers.
expect {
    forged_history = restore(snapshot({ ..init(7), history: opening_board }))
    forged_counts = restore(snapshot({ ..init(0), board: set_cell(Str.join_with(List.repeat("AAAAAAAAAAA", 11), ""), 60, king_cell) }))
    defender_corner = restore(snapshot(place([{ at: 60, piece: king_cell }, { at: 0, piece: defender_cell }], "attackers")))
    captured_playing = restore(snapshot(place([{ at: 38, piece: king_cell }, { at: 27, piece: attacker_cell }, { at: 37, piece: attacker_cell }, { at: 39, piece: attacker_cell }, { at: 49, piece: attacker_cell }], "defenders")))
    clamped = restore(snapshot({ ..init(7), level: 99, hints_used: 99, wins: 9999, plies: 999999 }))
    forged_history.history == "" and Str.contains(mv(forged_history, "undo").notice, "Nothing to undo")
    and forged_counts == init(0) and defender_corner == init(0) and captured_playing == init(0)
    and clamped.level == 5 and clamped.hints_used == 5 and clamped.wins == 999 and clamped.plies == 10000
}

# Oracle (R4.16): selectable difficulty updates emitted Cohort fields in records().
expect {
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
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

expect {
    ar_init_rec = records(init(0))
    ar_done_rec = records({ ..init(0), phase: "finished", winner: "defenders", ending: "escape" })
    ar_hint_rec = records({ ..init(0), hints_used: 1 })
    Str.contains(ar_init_rec, "\"app_result\"")
    and Str.contains(ar_init_rec, "\"app_id\":\"hnefatafl\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"match\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_done_rec, "\"outcome\":\"defenders_wins\"")
    and Str.contains(ar_hint_rec, "\"leaderboard_eligible\":false")
}
