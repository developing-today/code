import lib.RocJson
import lib.RocText
import primitives.Cohort

# A game of Go on a 9x9 board, scored by area with a komi of 7, for two
# players or against the CPU playing O.
#
# State is an 81-character board string (nine rows of nine, top row
# first), the board before the last move (for the ko rule), whose turn it
# is, how many passes in a row have just been played, the move count, the
# winner, whether the CPU plays O, a note for the player, and the series
# score across games. X (black) moves first. Players send a point as two
# digits, row then column ("44" is the centre), click it on the rendered
# board, or send a command: "pass", "hint" (the best move for the side to
# move), "cpu" (toggle the CPU playing O; it replies inside the same
# update), "resign", "next" (a new game once this one is over, keeping
# the CPU setting and series score), "help", or "reset" (everything
# cleared). Commands are case-insensitive. A stone that leaves an
# opponent group without liberties captures it; a move that leaves its
# own group without liberties, or that recreates the board from before
# the opponent's last move (ko), is ignored. Two passes in a row end the
# game: each side scores its stones plus the empty regions only it
# surrounds, and O adds 7. The winner of a finished game (by score or
# resignation) takes one series win, exactly once.

Model : {
    board : Str,
    previous : Str,
    turn : Str,
    passes : U64,
    plays : U64,
    winner : Str,
    cpu : Bool,
    note : Str,
    wins_x : U64,
    wins_o : U64,
    difficulty : Str,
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
empty_board = "---------------------------------------------------------------------------------"

komi : U64
komi = 7

init : U64 -> Model
init = |_seed| { board: empty_board, previous: empty_board, turn: "X", passes: 0, plays: 0, winner: "", cpu: Bool.False, note: "", wins_x: 0, wins_o: 0, difficulty: "normal" }

help_text : Str
help_text = "commands: two digits or click to play, pass, hint, cpu, resign, next, reset"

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
id_cohort_base_update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    cmd = lower_cmd(trimmed)
    if cmd == "reset" {
        init(0)
    } else if cmd == "cpu" {
        toggled = { ..model, cpu: !model.cpu, note: if model.cpu { "cpu off: two players" } else { "cpu on: cpu plays O" } }
        if toggled.cpu {
            maybe_cpu(toggled)
        } else {
            toggled
        }
    } else if cmd == "help" {
        { ..model, note: help_text }
    } else if cmd == "hint" {
        if model.winner != "" {
            { ..model, note: "game over: send next for a new game" }
        } else {
            choice = best_move(model)
            { ..model, note: if choice > 80 { "hint: pass" } else { "hint: play ${point_text(choice)}" } }
        }
    } else if cmd == "next" {
        if model.winner != "" {
            { ..init(0), cpu: model.cpu, note: "new game: X to move", wins_x: model.wins_x, wins_o: model.wins_o }
        } else {
            { ..model, note: "ERROR: game is not over yet" }
        }
    } else if cmd == "resign" {
        if model.winner != "" {
            model
        } else {
            victor = other(model.turn)
            finish_game(model, victor, "${victor} wins by resignation")
        }
    } else if model.winner != "" {
        model
    } else if cmd == "pass" {
        maybe_cpu(apply_pass(model))
    } else {
        moved = apply_move(model, move_of(trimmed))
        if moved.plays == model.plays {
            model
        } else {
            maybe_cpu(moved)
        }
    }
}

## The board as nine rows of nine points, top row first, then the status
## line (move count, passes and side to move or the winner, the live
## area score including komi, the series score and the CPU setting), a
## button row, the note when there is one, and a danger line when the
## side to move has a group in atari. Row r of the view is board row r
## and column c is board column c, so a pointer click at surface cell
## (c, r) names that point.
view : Model -> Str
view = |model| {
    cells = Str.to_utf8(model.board)
    totals = score(cells)
    live = "score X=${totals.x.to_str()} O=${totals.o.to_str()}"
    state = if model.winner != "" {
        result = if model.winner == "draw" { "draw" } else { "winner=${model.winner}" }
        "${live} ${result} passes=${model.passes.to_str()}"
    } else {
        "passes=${model.passes.to_str()} next=${model.turn} ${live}"
    }
    cpu_text = if model.cpu { "on" } else { "off" }
    status = "plays=${model.plays.to_str()} ${state} series X=${model.wins_x.to_str()} O=${model.wins_o.to_str()} cpu=${cpu_text}"
    note_line = if model.note != "" { "\n${model.note}" } else { "" }
    danger_line = if in_atari(model) { "\nDANGER: a group is in atari" } else { "" }
    "${rows_text(cells)}${status}\n[Pass] [Hint] [Cpu] [Resign] [Next] [Reset]${note_line}${danger_line}"
}

## This program wants nothing from the host.
wants : Model -> Str
wants = |_model| "{}"

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

result_outcome : Model -> Str
result_outcome = |model| if model.winner != "" model.winner else "in_progress"

result_summary : Model -> Str
result_summary = |model| {
    totals = score(Str.to_utf8(model.board))
    points = "${totals.x.to_str()}-${totals.o.to_str()}"
    if model.winner == "draw" {
        "Draw at ${points} after ${model.plays.to_str()} moves"
    } else if model.winner != "" and model.passes < 2 {
        "${model.winner} wins by resignation after ${model.plays.to_str()} moves"
    } else if model.winner != "" {
        "${model.winner} wins ${points} after ${model.plays.to_str()} moves"
    } else {
        "In progress (${model.plays.to_str()} moves)"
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
        id_scale_json_u64_all(raw, "\"wins_x\":", d, "")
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
        { key: "board", value: RocJson.String(model.board) },
        { key: "turn", value: RocJson.String(model.turn) },
        { key: "passes", value: RocJson.Number(model.passes.to_str()) },
        { key: "plays", value: RocJson.Number(model.plays.to_str()) },
        { key: "winner", value: RocJson.String(model.winner) },
        { key: "cpu", value: RocJson.Bool(model.cpu) },
        { key: "wins_x", value: RocJson.Number(model.wins_x.to_str()) },
        { key: "wins_o", value: RocJson.Number(model.wins_o.to_str()) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("go") },
                { key: "result_kind", value: RocJson.String("match") },
                { key: "players", value: RocJson.Array([RocJson.String("X"), RocJson.String("O")]) },
                { key: "outcome", value: RocJson.String(result_outcome(model)) },
                { key: "summary", value: RocJson.String(result_summary(model)) },
            ]),
        },
    ]),
)

## A snapshot is the side to move ("X", "O", or "-" once the game is
## over), the passes in a row as one digit, the board, the board before the
## last move, then the move count and a "|cpu|wins_x|wins_o" suffix (cpu
## as one digit). A winner the board cannot show (a resignation, where
## fewer than two passes were played) and a non-empty note ride after
## that as "|winner" and "|winner|note"; notes never contain "|". Older
## snapshots without the suffix still restore, with the CPU off and no
## series wins. A scored winner follows from the board.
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
    cpu_digit = if model.cpu { "1" } else { "0" }
    base = "${model.turn}${model.passes.to_str()}${model.board}${model.previous}${model.plays.to_str()}|${cpu_digit}|${model.wins_x.to_str()}|${model.wins_o.to_str()}"
    if model.note != "" {
        "${base}|${model.winner}|${model.note}"
    } else if model.winner != "" and model.passes < 2 {
        "${base}|${model.winner}"
    } else {
        base
    }
}

## A snapshot is only taken back if play could leave it: two boards of 81
## known points, every stone's group with a liberty, and a side to move
## with no more than one pass behind it, or "-" after two passes (scored)
## or a resignation naming its winner. Anything else restores a new game.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    turn = byte_str(bytes, 0)
    passes = byte_str(bytes, 1)
    points = indices(Str.to_utf8(empty_board))
    cells = List.map(points, |i| cell_at(bytes, 2 + i))
    before = List.map(points, |i| cell_at(bytes, 83 + i))
    fields = Str.split_on(bytes_to_str(List.drop_first(bytes, 164), ""), "|")
    field_count = List.len(fields)
    plays_text = field_at(fields, 0)
    cpu_text = field_at(fields, 1)
    winner_text = if field_count >= 5 { field_at(fields, 4) } else { "" }
    note_text = if field_count == 6 { field_at(fields, 5) } else { "" }
    numbers_ok = List.all([plays_text, field_at(fields, 2), field_at(fields, 3)], |t| field_count == 1 or is_u64_text(t)) and is_u64_text(plays_text)
    shape_ok = field_count == 1 or field_count == 4 or field_count == 5 or field_count == 6
    cpu_ok = field_count == 1 or cpu_text == "0" or cpu_text == "1"
    winner_shape_ok = if field_count == 5 {
        winner_text == "X" or winner_text == "O"
    } else if field_count == 6 {
        (winner_text == "" or winner_text == "X" or winner_text == "O" or winner_text == "draw") and note_text != "" and List.len(Str.to_utf8(note_text)) <= 160 and List.all(Str.to_utf8(note_text), |b| b >= 32 and b <= 126)
    } else {
        Bool.True
    }
    known = List.len(bytes) > 164 and List.all(List.concat(cells, before), |c| c == empty_cell or c == x_mark or c == o_mark)
    breathing = List.all(indices(cells), |i| cell_at(cells, i) == empty_cell or has_liberty(cells, group_of(cells, i)))
    scored = final_winner(cells)
    turn_ok = if turn == "X" or turn == "O" {
        (passes == "0" or passes == "1") and winner_text == ""
    } else if turn == "-" and passes == "2" {
        winner_text == "" or winner_text == scored
    } else {
        turn == "-" and (passes == "0" or passes == "1") and (winner_text == "X" or winner_text == "O")
    }
    if !known or !breathing or !turn_ok or !numbers_ok or !shape_ok or !cpu_ok or !winner_shape_ok {
        init(0)
    } else {
        board = bytes_to_str(cells, empty_board)
        previous = bytes_to_str(before, empty_board)
        pass_count = if passes == "2" {
            2
        } else if passes == "1" {
            1
        } else {
            0
        }
        winner = if turn == "X" or turn == "O" {
            ""
        } else if passes == "2" {
            scored
        } else {
            winner_text
        }
        {
            board: board,
            previous: previous,
            turn: turn,
            passes: pass_count,
            plays: u64_or_zero(plays_text),
            winner: winner,
            cpu: cpu_text == "1",
            note: note_text,
            wins_x: if field_count == 1 { 0 } else { u64_or_zero(field_at(fields, 2)) },
            wins_o: if field_count == 1 { 0 } else { u64_or_zero(field_at(fields, 3)) },
            difficulty: "normal",
        }
    }
}

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "go attempted to encode an invalid or oversized JSON value"
}

bytes_to_str : List(U8), Str -> Str
bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) {
    Ok(text) => text
    Err(_) => fallback
}

## A non-negative integer field; 255 when absent or not a U64.

empty_cell : U8
empty_cell = 45 # '-'

x_mark : U8
x_mark = 88 # 'X'

o_mark : U8
o_mark = 79 # 'O'

mark_of : Str -> U8
mark_of = |turn| if turn == "O" o_mark else x_mark

other : Str -> Str
other = |turn| if turn == "X" "O" else "X"

## Commands match in any case; a click's JSON is never compared this way,
## it goes to `move_of` as sent.
lower_cmd : Str -> Str
lower_cmd = |word| bytes_to_str(List.map(Str.to_utf8(word), |b| if b >= 65 and b <= 90 { b + 32 } else { b }), word)

## A board index as two digits, row then column.
point_text : U64 -> Str
point_text = |index| "${(index / 9).to_str()}${(index % 9).to_str()}"

field_at : List(Str), U64 -> Str
field_at = |fields, index|
    match List.get(fields, index) {
        Ok(text) => text
        Err(_) => ""
    }

is_u64_text : Str -> Bool
is_u64_text = |text|
    match U64.from_str(text) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

u64_or_zero : Str -> U64
u64_or_zero = |text|
    match U64.from_str(text) {
        Ok(n) => n
        Err(_) => 0
    }

## How many distinct empty points a group touches.
liberty_count : List(U8), List(U64) -> U64
liberty_count = |cells, points| {
    liberties = List.fold(
        points,
        [],
        |acc, point| List.fold(
            neighbours(point),
            acc,
            |seen, n| if cell_at(cells, n) == empty_cell and !member(seen, n) { List.append(seen, n) } else { seen },
        ),
    )
    List.len(liberties)
}

## Whether the side to move has a group with exactly one liberty.
in_atari : Model -> Bool
in_atari = |model| {
    cells = Str.to_utf8(model.board)
    mark = mark_of(model.turn)
    model.winner == "" and List.any(indices(cells), |i| cell_at(cells, i) == mark and liberty_count(cells, group_of(cells, i)) == 1)
}

## The worth of a legal move, offset by 100 so the atari penalty cannot
## take it below zero: captures dominate, then the resulting group's
## liberties (capped at six), contact with opponent and own stones, and
## a centre bonus, less a penalty for landing in atari without capturing.
move_value : List(U8), List(U8), U64, U8 -> U64
move_value = |cells, placed, index, mark| {
    opponent = if mark == x_mark { o_mark } else { x_mark }
    captures = count(cells, opponent) - count(placed, opponent)
    liberties = liberty_count(placed, group_of(placed, index))
    capped = if liberties > 6 { 6 } else { liberties }
    beside_opponent = List.len(List.keep_if(neighbours(index), |n| cell_at(cells, n) == opponent))
    beside_own = List.len(List.keep_if(neighbours(index), |n| cell_at(cells, n) == mark))
    row = index / 9
    col = index % 9
    row_gap = if row >= 4 { row - 4 } else { 4 - row }
    col_gap = if col >= 4 { col - 4 } else { 4 - col }
    centre = if row_gap + col_gap >= 4 { 0 } else { 4 - (row_gap + col_gap) }
    penalty = if liberties == 1 and captures == 0 { 8 } else { 0 }
    100 + captures * 12 + capped + beside_opponent * 2 + beside_own + centre - penalty
}

## The best legal point for the side to move by `move_value`, the lowest
## index winning a tie; 255 when no move is legal.
best_move : Model -> U64
best_move = |model| {
    cells = Str.to_utf8(model.board)
    before = Str.to_utf8(model.previous)
    mark = mark_of(model.turn)
    best = List.fold(
        indices(cells),
        { index: 255, value: 0 },
        |acc, index| {
            placed = place(cells, before, index, mark)
            if List.len(placed) == 0 {
                acc
            } else {
                value = move_value(cells, placed, index, mark)
                if value > acc.value { { index: index, value: value } } else { acc }
            }
        },
    )
    best.index
}

## The model after the side to move plays `index`; unchanged when the
## move is illegal.
apply_move : Model, U64 -> Model
apply_move = |model, index| {
    placed = place(Str.to_utf8(model.board), Str.to_utf8(model.previous), index, mark_of(model.turn))
    if List.len(placed) == 0 {
        model
    } else {
        { ..model, board: bytes_to_str(placed, empty_board), previous: model.board, turn: other(model.turn), passes: 0, plays: model.plays + 1, note: "" }
    }
}

## End the game with `victor` ("X", "O" or "draw"), awarding the series
## win. Only called on the move or command that ends the game, and every
## later command is blocked by the winner, so the win counts once.
finish_game : Model, Str, Str -> Model
finish_game = |model, victor, note| {
    wins_x = if victor == "X" { model.wins_x + 1 } else { model.wins_x }
    wins_o = if victor == "O" { model.wins_o + 1 } else { model.wins_o }
    { ..model, turn: "-", winner: victor, note: note, wins_x: wins_x, wins_o: wins_o }
}

## The model after the side to move passes; a second pass in a row ends
## the game, scored by area.
apply_pass : Model -> Model
apply_pass = |model| {
    passed = { ..model, previous: model.board, turn: other(model.turn), passes: model.passes + 1, plays: model.plays + 1, note: "" }
    if passed.passes >= 2 {
        victor = final_winner(Str.to_utf8(model.board))
        finish_game(passed, victor, if victor == "draw" { "game over: draw" } else { "game over: ${victor} wins" })
    } else {
        passed
    }
}

## When the CPU plays O and it is O's turn in a live game, the CPU moves
## at once: its best point, or a pass when no move is legal or the game
## has already run to 140 plays.
maybe_cpu : Model -> Model
maybe_cpu = |model| {
    if model.cpu and model.turn == "O" and model.winner == "" {
        choice = if model.plays >= 140 { 255 } else { best_move(model) }
        if choice > 80 {
            passed = apply_pass(model)
            if passed.winner != "" {
                passed
            } else {
                { ..passed, note: "cpu passed" }
            }
        } else {
            { ..apply_move(model, choice), note: "cpu played ${point_text(choice)}" }
        }
    } else {
        model
    }
}

byte_str : List(U8), U64 -> Str
byte_str = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => bytes_to_str([b], "")
        Err(_) => ""
    }

cell_at : List(U8), U64 -> U8
cell_at = |cells, index|
    match List.get(cells, index) {
        Ok(byte) => byte
        Err(_) => empty_cell
    }

count : List(U8), U8 -> U64
count = |cells, mark| List.len(List.keep_if(cells, |c| c == mark))

indices : List(U8) -> List(U64)
indices = |cells| List.map_with_index(cells, |_cell, index| index)

member : List(U64), U64 -> Bool
member = |list, x| !List.all(list, |y| y != x)

## The points next to `index`: up, down, left and right, inside the board.
neighbours : U64 -> List(U64)
neighbours = |index| {
    row = index / 9
    col = index % 9
    up = if row > 0 [index - 9] else []
    down = if row < 8 [index + 9] else []
    left = if col > 0 [index - 1] else []
    right = if col < 8 [index + 1] else []
    List.concat(List.concat(up, down), List.concat(left, right))
}

## Every point connected to `start` through points of the same colour,
## `start` included. Works for empty regions as well as stones.
group_of : List(U8), U64 -> List(U64)
group_of = |cells, start| explore(cells, cell_at(cells, start), [start], [start])

explore : List(U8), U8, List(U64), List(U64) -> List(U64)
explore = |cells, colour, stack, seen|
    match List.last(stack) {
        Err(_) => seen
        Ok(point) => {
            fresh = List.keep_if(neighbours(point), |n| cell_at(cells, n) == colour and !member(seen, n))
            explore(cells, colour, List.concat(List.drop_last(stack, 1), fresh), List.concat(seen, fresh))
        }
    }

touches : List(U8), List(U64), U8 -> Bool
touches = |cells, points, colour| !List.all(points, |p| List.all(neighbours(p), |n| cell_at(cells, n) != colour))

has_liberty : List(U8), List(U64) -> Bool
has_liberty = |cells, points| touches(cells, points, empty_cell)

set_points : List(U8), List(U64), U8 -> List(U8)
set_points = |cells, points, mark|
    List.fold(
        points,
        cells,
        |acc, index| match List.set(acc, index, mark) {
            Ok(updated) => updated
            Err(_) => acc
        },
    )

## The board after `mark` plays `index`, with any opponent groups it leaves
## without liberties taken off; empty when the move is illegal (an occupied
## or off-board point, suicide, or a ko recapture that recreates `before`).
place : List(U8), List(U8), U64, U8 -> List(U8)
place = |cells, before, index, mark|
    if index > 80 or cell_at(cells, index) != empty_cell {
        []
    } else {
        opponent = if mark == x_mark o_mark else x_mark
        stone = set_points(cells, [index], mark)
        captured = List.fold(
            neighbours(index),
            stone,
            |acc, n| {
                if cell_at(acc, n) == opponent {
                    chain = group_of(acc, n)
                    if has_liberty(acc, chain) acc else set_points(acc, chain, empty_cell)
                } else {
                    acc
                }
            },
        )
        if !has_liberty(captured, group_of(captured, index)) or captured == before {
            []
        } else {
            captured
        }
    }

## Area score: each side's stones plus the empty regions only its stones
## border; O adds the komi.
score : List(U8) -> { x : U64, o : U64 }
score = |cells| {
    regions = List.fold(
        indices(cells),
        { seen: [], x: 0, o: 0 },
        |acc, i| {
            if cell_at(cells, i) != empty_cell or member(acc.seen, i) {
                acc
            } else {
                region = group_of(cells, i)
                size = List.len(region)
                by_x = touches(cells, region, x_mark)
                by_o = touches(cells, region, o_mark)
                seen = List.concat(acc.seen, region)
                if by_x and !by_o {
                    { seen: seen, x: acc.x + size, o: acc.o }
                } else if by_o and !by_x {
                    { seen: seen, x: acc.x, o: acc.o + size }
                } else {
                    { seen: seen, x: acc.x, o: acc.o }
                }
            }
        },
    )
    { x: count(cells, x_mark) + regions.x, o: count(cells, o_mark) + regions.o + komi }
}

final_winner : List(U8) -> Str
final_winner = |cells| {
    totals = score(cells)
    if totals.x > totals.o {
        "X"
    } else if totals.o > totals.x {
        "O"
    } else {
        "draw"
    }
}

## A point as two digits "rc" (row then column, each 0-8) as a board
## index; 255 means "not a move".
parse_point : Str -> U64
parse_point = |ev| {
    bytes = Str.to_utf8(ev)
    if List.len(bytes) == 2 {
        row = digit_at(bytes, 0)
        col = digit_at(bytes, 1)
        if row <= 8 and col <= 8 row * 9 + col else 255
    } else {
        255
    }
}

digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(digit) => if digit >= 48 and digit <= 56 digit.to_u64() - 48 else 255
        Err(_) => 255
    }

## The point an input names: two digits "rc", or a pointer click on the
## board. 255 means "not a move".
move_of : Str -> U64
move_of = |ev| {
    point = parse_point(ev)
    if point <= 80 point else click_point(ev)
}

## A primary click on a board point plays it. `view` draws board row r as
## surface row r and column c as surface column c, so a click at (c, r)
## with c <= 8 and r <= 8 names point r * 9 + c. Only the click-classified
## primary `release` counts: the press before it, drags, long presses,
## other buttons, and clicks off the board are not moves.
click_point : Str -> U64
click_point = |ev| match RocJson.decode(ev) {
    Ok(doc) => {
        is_release = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release"
        is_click = is_release and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
        x = RocJson.get_number_u64_or(doc, "x", 255)
        y = RocJson.get_number_u64_or(doc, "y", 255)
        if is_click and y <= 8 and x <= 8 y * 9 + x else 255
    }
    Err(_) => 255
}

## Nine rows of nine points, each ending in a newline.
rows_text : List(U8) -> Str
rows_text = |cells| {
    bytes = List.fold(
        List.map_with_index(cells, |cell, index| { cell: cell, index: index }),
        [],
        |acc, entry| {
            with_cell = List.append(acc, entry.cell)
            if entry.index % 9 == 8 List.append(with_cell, 10) else with_cell
        },
    )
    bytes_to_str(bytes, "")
}

# --- expects ---------------------------------------------------------------

play : List(Str) -> Model
play = |moves| List.fold(moves, init(0), |m, mv| update(m, 1, mv))

expect List.len(Str.to_utf8(empty_board)) == 81
expect Str.contains(view(init(0)), "---------\n---------\nplays=0 passes=0 next=X")

# A stone that takes an opponent group's last liberty captures it.
expect {
    taken = play(["01", "00", "10"])
    taken.board == "-X-------X-----------------------------------------------------------------------" and taken.turn == "O" and taken.plays == 3
}

# Suicide is ignored: O cannot fill its own last liberty in the corner.
expect {
    boxed = play(["01", "88", "10"])
    update(boxed, 1, "00") == boxed
}

# Ko: X takes at 12; O may not retake at once, but may after playing
# elsewhere.
ko_fight : List(Str)
ko_fight = ["10", "02", "01", "22", "21", "13", "88", "11", "12"]

expect {
    taken = play(ko_fight)
    taken.board == "-XO------X-XO------XO-----------------------------------------------------------X" and update(taken, 1, "11") == taken
}
expect play(List.concat(ko_fight, ["77", "86", "11"])).board == "-XO------XO-O------XO-------------------------------------------------O-------X-X"

# Occupied points, off-board points and anything that is not a point are
# ignored.
expect update(play(["44"]), 1, "44") == play(["44"])
expect update(init(0), 1, "49") == init(0)
expect update(init(0), 1, "4") == init(0)
expect update(init(0), 1, "x") == init(0)
expect update(init(0), 1, "{not json") == init(0)

# Two passes in a row end the game, scored by area with komi.
expect {
    passed = play(["pass", "pass"])
    passed.winner == "O" and passed.turn == "-" and Str.contains(view(passed), "plays=2 score X=0 O=7 winner=O")
}
expect play(["pass", "44", "pass"]).winner == "" and play(["pass", "44", "pass"]).passes == 1

walls : Model
walls = play(List.concat(["04", "05", "14", "15", "24", "25", "34", "35", "44", "45", "54", "55", "64", "65", "74", "75", "84", "85"], ["pass", "pass"]))

expect walls.winner == "X" and walls.plays == 20 and walls.board == "----XO-------XO-------XO-------XO-------XO-------XO-------XO-------XO-------XO---"
expect Str.contains(view(walls), "\nplays=20 score X=45 O=43 winner=X")
expect update(walls, 1, "00") == walls
expect update(walls, 1, "reset") == init(0)
expect update(walls, 1, "  reset\n") == init(0)

opening : List(Str)
opening = ["45", "21", "57", "06", "11", "81", "15", "56", "08", "80", "35", "04", "17", "73", "71", "13", "43", "20", "52", "41", "03", "78", "58", "14", "27", "66", "67", "63", "05", "64"]

ending : List(Str)
ending = ["68", "46", "07", "31", "02", "74", "24", "40", "60", "26", "83", "23", "87", "48", "88", "33", "22", "37", "70", "25", "54", "72", "10", "61", "01", "76", "34", "65", "86", "82"]

long_game : Model
long_game = play(List.concat(opening, ending))

expect long_game.board == "-XXXOXOXXXX-OOX-X-OOXOXOOX--O-OXX-O-OO-X-XO-O--X-X-OXXXO-OOOOXXXXOOO-O-OOOOX--XXX" and long_game.turn == "X" and long_game.plays == 60

# Snapshots round-trip, and positions play could not leave restore a new
# game.
expect restore(snapshot(init(0))) == init(0)
expect restore(snapshot(play(ko_fight))) == play(ko_fight)
expect restore(snapshot(walls)) == walls
expect restore(snapshot(long_game)) == long_game
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect restore("X0${empty_board}${empty_board}") == init(0)
expect restore("-0${empty_board}${empty_board}0") == init(0)
expect restore("X2${empty_board}${empty_board}0") == init(0)
expect restore("X0XO-------O-----------------------------------------------------------------------${empty_board}2") == init(0)

expect Str.contains(records(walls), "\"result_kind\":\"match\"")
expect Str.contains(records(walls), "\"summary\":\"X wins 45-43 after 20 moves\"")
expect Str.contains(records(play(["44"])), "\"outcome\":\"in_progress\"")

## Pointer clicks: a click release on a point plays it; the press before
## it, slow releases and clicks off the board leave the game alone.
click_release = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
press_at = "{\"environment\":\"android\",\"event\":\"press\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":4,\"y\":4}"
slow_release = "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":300,\"is_click\":false,\"pointer_id\":0,\"type\":\"pointer\",\"x\":4,\"y\":4}"

expect update(init(0), 1, click_release("5", "2")) == play(["25"])
expect update(init(0), 1, press_at) == init(0)
expect update(init(0), 1, slow_release) == init(0)
expect update(init(0), 1, click_release("4", "9")) == init(0)
expect update(init(0), 1, click_release("9", "4")) == init(0)

# Resume from a mid-game checkpoint and finish with a mix of keyboard and
# pointer moves: the result matches the game played straight through.
expect {
    checkpoint = play(opening)
    restored = restore(snapshot(checkpoint))
    finished = List.fold(
        List.append(List.drop_last(ending, 1), click_release("2", "8")),
        restored,
        |m, mv| update(m, 1, mv),
    )
    restored == checkpoint and finished == long_game and records(finished) == records(long_game)
}

# The CPU plays O inside the same update: it answers the centre at 34,
# and the view shows the live score, series, CPU setting and buttons.
expect {
    answered = play(["CPU", "44"])
    answered.plays == 2 and answered.turn == "X" and answered.cpu and count(Str.to_utf8(answered.board), o_mark) == 1 and Str.contains(view(answered), "----O----\n----X----") and Str.contains(view(answered), "score X=1 O=8") and Str.contains(view(answered), "series X=0 O=0 cpu=on") and Str.contains(view(answered), "[Pass] [Hint] [Cpu] [Resign] [Next] [Reset]") and Str.contains(view(answered), "cpu played 34")
}

# Toggling the CPU on during O's turn moves at once; toggling it back
# off leaves O to the players.
expect {
    joined = play(["44", "cpu"])
    left = play(["cpu", "cpu", "44"])
    joined.plays == 2 and joined.turn == "X" and left.plays == 1 and left.turn == "O" and !left.cpu
}

# A hint names the best point for the side to move; help lists the
# commands. Neither spends a move.
expect {
    hinted = update(init(0), 1, "Hint")
    helped = update(init(0), 1, "HELP")
    hinted.note == "hint: play 44" and hinted.plays == 0 and Str.contains(view(hinted), "hint: play 44") and Str.contains(helped.note, "cpu") and Str.contains(helped.note, "resign") and helped.plays == 0
}

# Resignation ends the game for the other side and counts one series
# win; repeating it, or passing, after the end changes nothing.
expect {
    resigned = play(["44", "RESIGN"])
    resigned.winner == "X" and resigned.turn == "-" and resigned.wins_x == 1 and resigned.wins_o == 0 and update(resigned, 1, "resign") == resigned and update(resigned, 1, "pass") == resigned
}
expect {
    passed = play(["pass", "pass"])
    passed.wins_o == 1 and passed.wins_x == 0 and update(passed, 1, "resign") == passed
}

# "next" only starts a new game once this one is over, keeping the CPU
# setting and the series score.
expect {
    early = update(play(["44"]), 1, "next")
    fresh = play(["cpu", "44", "resign", "Next"])
    early.plays == 1 and Str.contains(early.note, "ERROR") and fresh.board == empty_board and fresh.plays == 0 and fresh.turn == "X" and fresh.cpu and fresh.wins_o == 1 and play(["cpu", "44", "resign", "next", "44"]).plays == 2
}

# A group of the side to move with one liberty raises the danger line.
expect Str.contains(view(play(["00", "01", "88", "87"])), "DANGER: a group is in atari")

# Snapshots carry the CPU setting and series wins, through a resignation
# as well; records publish them too.
expect {
    settled = play(["cpu", "44", "resign"])
    restored = restore(snapshot(settled))
    restored == settled and restored.cpu and restored.wins_o == 1 and Str.contains(records(settled), "\"cpu\":true") and Str.contains(records(settled), "\"wins_o\":1") and Str.contains(records(settled), "\"wins_x\":0")
}

# A legacy snapshot without the suffix restores with the CPU off and no
# series wins, keeping the position.
expect {
    answered = play(["cpu", "44"])
    legacy = field_at(Str.split_on(snapshot(answered), "|"), 0)
    restored = restore(legacy)
    !restored.cpu and restored.wins_x == 0 and restored.wins_o == 0 and restored.board == answered.board and restored.plays == 2 and restored.turn == "X"
}

# A CPU game the human only passes in still finishes: the CPU fills the
# board, passes once the game runs long, and takes the series win once.
expect {
    finished = List.fold(List.repeat("pass", 100), play(["cpu", "44"]), |m, mv| update(m, 1, mv))
    finished.winner == "O" and finished.wins_o == 1 and finished.wins_x == 0 and finished.plays >= 140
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
    sample = "{\"wins_x\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"wins_x\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"wins_x\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"wins_x\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
