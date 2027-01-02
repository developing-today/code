import lib.RocJson
import lib.RocText
import primitives.Cohort

# Reversi on an 8x8 board: two players, or solo against the CPU.
# Finished boards tally series wins; next/reset starts a new round
# and the CPU searches deeper every round (greedy, then 2, then 3
# plies), so the rival escalates instead of replaying the same game.
#
# State is a 64-character board string (eight rows of eight, top row
# first), whose turn it is, the count of moves played, and the winner.
# Players send a cell as two digits, row then column ("23" is row 2,
# column 3), click a cell on the rendered board, or send "reset". A move
# must flip at least one line of the opponent's pieces; anything else is
# ignored. A player with no legal move is passed over, and the game ends
# when neither side can move, won by whoever holds more pieces.

Model : {
    board : Str,
    turn : Str,
    plays : U64,
    winner : Str,
    cpu : Bool,
    round : U64,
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

## The opening position: O on the main diagonal of the centre square and X
## on the other, with X to move.
start_board : Str
start_board = "---------------------------OX------XO---------------------------"

init : U64 -> Model
init = |_seed| { difficulty: "normal", board: start_board, turn: "X", plays: 0, winner: "", cpu: Bool.False, round: 1, wins_x: 0, wins_o: 0 }

fresh : Model, U64 -> Model
fresh = |m, round| { difficulty: "normal", board: start_board, turn: "X", plays: 0, winner: "", cpu: m.cpu, round: round, wins_x: m.wins_x, wins_o: m.wins_o }

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => m
        }
    } else {
        { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    if trimmed == "reset" or trimmed == "RESET" {
        if model.winner != "" { fresh(model, model.round + 1) } else { fresh(model, model.round) }
    } else if trimmed == "next" and model.winner != "" {
        fresh(model, model.round + 1)
    } else if trimmed == "solo" or trimmed == "cpu" {
        solo = { ..model, cpu: Bool.True }
        if solo.turn == "O" and solo.winner == "" { cpu_reply(solo) } else { solo }
    } else if trimmed == "versus" or trimmed == "2p" {
        { ..model, cpu: Bool.False }
    } else if trimmed == "hint" {
        model
    } else {
        index = move_of(trimmed)
        if model.winner != "" or index > 63 {
            model
        } else {
            cells = Str.to_utf8(model.board)
            me = mark_of(model.turn)
            flipped = flips(cells, index, me)
            if List.len(flipped) == 0 {
                model
            } else {
                placed = set_cells(cells, List.append(flipped, index), me)
                opponent = other(me)
                next_board = bytes_to_str(placed, start_board)
                plays = model.plays + 1
                moved =
                    if has_move(placed, opponent) {
                        { ..model, board: next_board, turn: mark_name(opponent), plays: plays, winner: "" }
                    } else if has_move(placed, me) {
                        # The opponent has no legal move, so they pass.
                        { ..model, board: next_board, turn: mark_name(me), plays: plays, winner: "" }
                    } else {
                        winner = final_winner(placed)
                        {
                            ..model, board: next_board, turn: "-", plays: plays, winner: winner,
                            wins_x: model.wins_x + (if winner == "X" { 1 } else { 0 }),
                            wins_o: model.wins_o + (if winner == "O" { 1 } else { 0 }),
                        }
                    }
                if moved.cpu and moved.turn == "O" and moved.winner == "" { cpu_reply(moved) } else { moved }
            }
        }
    }
}

## Best move for `me`: flips plus corner/edge value, minus the
## opponent's resulting mobility (and a heavy penalty for handing
## over a corner). Deterministic; ties keep the earliest cell.
move_score : List(U8), U64, U8 -> U64
move_score = |cells, index, me| {
    flipped = flips(cells, index, me)
    placed = set_cells(cells, List.append(flipped, index), me)
    foe = other(me)
    foe_moves = List.keep_if(indices(placed), |i| !List.is_empty(flips(placed, i, foe)))
    corner = List.contains([0, 7, 56, 63], index)
    edge = index / 8 == 0 or index / 8 == 7 or index % 8 == 0 or index % 8 == 7
    gives_corner = List.any(foe_moves, |i| List.contains([0, 7, 56, 63], i))
    base = 100 + List.len(flipped) * 10 + (if corner { 60 } else if edge { 8 } else { 0 })
    penalty = List.len(foe_moves) * 3 + (if gives_corner and !corner { 50 } else { 0 })
    if base > penalty { base - penalty } else { 0 }
}

best_move : List(U8), U8 -> U64
best_move = |cells, me| {
    legal_moves = List.keep_if(indices(cells), |i| !List.is_empty(flips(cells, i, me)))
    List.fold(legal_moves, 255, |best, i|
        if best == 255 or move_score(cells, i, me) > move_score(cells, best, me) { i } else { best })
}

moves_for : List(U8), U8 -> List(U64)
moves_for = |cells, me| List.keep_if(indices(cells), |i| !List.is_empty(flips(cells, i, me)))

weight : U64 -> U64
weight = |i|
    if i == 0 or i == 7 or i == 56 or i == 63 { 30 }
    else if List.any([1, 6, 8, 9, 14, 15, 48, 49, 54, 55, 57, 62], |bad| bad == i) { 0 }
    else if i < 8 or i > 55 or i % 8 == 0 or i % 8 == 7 { 10 }
    else { 5 }

pos_score : List(U8), U8 -> U64
pos_score = |cells, me| List.fold(indices(cells), 0, |acc, i| if cell_at(cells, i) == me { acc + weight(i) } else { acc })

eval_o : List(U8) -> U64
eval_o = |cells|
    100000 + count(cells, o_mark) * 10 + pos_score(cells, o_mark) + List.len(moves_for(cells, o_mark)) * 5
    - (count(cells, x_mark) * 10 + pos_score(cells, x_mark) + List.len(moves_for(cells, x_mark)) * 5)

search_value : List(U8), U8, U64 -> U64
search_value = |cells, me, depth| {
    moves = moves_for(cells, me)
    if depth == 0 or (List.is_empty(moves) and List.is_empty(moves_for(cells, other(me)))) {
        eval_o(cells)
    } else if List.is_empty(moves) {
        search_value(cells, other(me), depth - 1)
    } else {
        List.fold(moves, if me == o_mark { 0 } else { 999999999 }, |best, i| {
            child = set_cells(cells, List.append(flips(cells, i, me), i), me)
            v = search_value(child, other(me), depth - 1)
            if me == o_mark { if v > best { v } else { best } } else if v < best { v } else { best }
        })
    }
}

best_cpu_depth : Model -> U64
best_cpu_depth = |model| {
    cells = Str.to_utf8(model.board)
    depth = if model.round >= 3 { 3 } else { model.round }
    picked = List.fold(moves_for(cells, o_mark), { index: 255, score: 0 }, |best, i| {
        child = set_cells(cells, List.append(flips(cells, i, o_mark), i), o_mark)
        v = search_value(child, x_mark, depth - 1)
        if v > best.score { { index: i, score: v } } else { best }
    })
    picked.index
}

## CPU plays O (repeating while X must pass) through the same update
## path a human move takes, so pass/win rules stay in one place.
cpu_reply : Model -> Model
cpu_reply = |model| {
    cells = Str.to_utf8(model.board)
    index = if model.round == 1 { best_move(cells, o_mark) } else { best_cpu_depth(model) }
    if index > 63 {
        model
    } else {
        next = update({ ..model, cpu: Bool.False }, 1, "${(index / 8).to_str()}${(index % 8).to_str()}")
        restored = { ..next, cpu: Bool.True }
        if restored.turn == "O" and restored.winner == "" { cpu_reply(restored) } else { restored }
    }
}

## The board as eight rows of eight cells, top row first, then the status
## line. Row r of the view is board row r and column c is board column c,
## so a pointer click at surface cell (c, r) names that cell.
view : Model -> Str
view = |model| {
    cells = Str.to_utf8(model.board)
    state = if model.winner == "draw" {
        "draw"
    } else if model.winner != "" {
        "winner=${model.winner}"
    } else {
        "next=${model.turn}"
    }
    counts = "X=${count(cells, x_mark).to_str()} O=${count(cells, o_mark).to_str()}"
    hint =
        if model.winner != "" { "[Next] [Reset]" }
        else {
            best = best_move(cells, mark_of(model.turn))
            "hint=${(best / 8).to_str()}${(best % 8).to_str()} (* = legal)  [Solo CPU] [Versus] [Reset]"
        }
    mode = "${if model.cpu { "solo vs CPU (you are X)" } else { "two players" }} round=${model.round.to_str()} wins=${model.wins_x.to_str()}-${model.wins_o.to_str()}"
    "${rows_text(model)}plays=${model.plays.to_str()} ${counts} ${state} ${mode}\n${hint}"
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
    cells = Str.to_utf8(model.board)
    score = "${count(cells, x_mark).to_str()}-${count(cells, o_mark).to_str()}"
    if model.winner == "draw" {
        "Draw at ${score} after ${model.plays.to_str()} moves"
    } else if model.winner != "" {
        "${model.winner} wins ${score} after ${model.plays.to_str()} moves"
    } else {
        "In progress (${model.plays.to_str()} moves, ${score})"
    }
}

# Board indexes a touch host may highlight. Start squares can repeat for
# pieces with several legal moves. After selection show only next landings.
tap_choices : Model -> List(U64)
tap_choices = |model|
    if model.winner != "" {
        []
    } else {
        cells = Str.to_utf8(model.board)
        me = mark_of(model.turn)
        List.keep_if(indices(cells), |i| !List.is_empty(flips(cells, i, me)))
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
        { key: "board", value: RocJson.String(model.board) },
        { key: "turn", value: RocJson.String(model.turn) },
        { key: "plays", value: RocJson.Number(model.plays.to_str()) },
        { key: "winner", value: RocJson.String(model.winner) },
        { key: "cpu", value: RocJson.Bool(model.cpu) },
        { key: "round", value: RocJson.Number(model.round.to_str()) },
        { key: "score", value: RocJson.Number(count(Str.to_utf8(model.board), x_mark).to_str()) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("reversi") },
                { key: "result_kind", value: RocJson.String("match") },
                { key: "players", value: RocJson.Array([RocJson.String("X"), RocJson.String("O")]) },
                { key: "outcome", value: RocJson.String(result_outcome(model)) },
                { key: "summary", value: RocJson.String(result_summary(model)) },
            ]),
        },
    ]),
)

## A snapshot is the side to move ("X", "O", or "-" once the game is
## over) followed by the 64-cell board. Moves played and the winner follow
## from the board, so nothing else is stored.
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
id_raw_snapshot = |model| "${model.turn}${model.board}${if model.cpu { "c" } else { "h" }}${(model.round % 10).to_str()}${(model.wins_x % 10).to_str()}${(model.wins_o % 10).to_str()}"

## A snapshot is only taken back if play could leave it: 64 known cells,
## the four centre cells filled (a piece is never removed), and a side to
## move that has a legal move, or "-" when neither side has one. Anything
## else restores a new game.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    suffix = List.len(bytes) == 69
    cpu = (match List.get(bytes, 65) { Ok(b) => b == 99 Err(_) => Bool.False })
    digit = |i| match List.get(bytes, i) { Ok(b) => if b >= 48 and b <= 57 { b.to_u64() - 48 } else { 99 } Err(_) => 99 }
    suffix_ok = !suffix or (digit(66) >= 1 and digit(66) <= 9 and digit(67) <= 9 and digit(68) <= 9)
    cells = List.sublist(bytes, { start: 1, len: 64 })
    turn_byte = match List.first(bytes) {
        Ok(b) => b
        Err(_) => empty_cell
    }
    known = List.len(cells) == 64 and List.all(cells, |c| c == empty_cell or c == x_mark or c == o_mark)
    centre = List.all([27, 28, 35, 36], |i| cell_at(cells, i) != empty_cell)
    consistent = if turn_byte == x_mark or turn_byte == o_mark {
        has_move(cells, turn_byte)
    } else if turn_byte == empty_cell {
        !has_move(cells, x_mark) and !has_move(cells, o_mark)
    } else {
        Bool.False
    }
    if !known or !centre or !consistent or !suffix_ok or (List.len(bytes) != 65 and List.len(bytes) != 66 and !suffix) {
        init(0)
    } else {
        board = bytes_to_str(cells, start_board)
        plays = count(cells, x_mark) + count(cells, o_mark) - 4
        base = { difficulty: "normal",
            board: board, turn: "X", plays: plays, winner: "", cpu: cpu,
            round: if suffix { digit(66) } else { 1 },
            wins_x: if suffix { digit(67) } else { 0 },
            wins_o: if suffix { digit(68) } else { 0 },
        }
        if turn_byte == empty_cell {
            { ..base, turn: "-", winner: final_winner(cells) }
        } else {
            { ..base, turn: mark_name(turn_byte) }
        }
    }
}

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "reversi attempted to encode an invalid or oversized JSON value"
}

bytes_to_str : List(U8), Str -> Str
bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) {
    Ok(text) => text
    Err(_) => fallback
}

empty_cell : U8
empty_cell = 45 # '-'

x_mark : U8
x_mark = 88 # 'X'

o_mark : U8
o_mark = 79 # 'O'

mark_of : Str -> U8
mark_of = |turn| if turn == "O" o_mark else x_mark

mark_name : U8 -> Str
mark_name = |cell| if cell == o_mark "O" else "X"

other : U8 -> U8
other = |mark| if mark == x_mark o_mark else x_mark

## A cell as two digits "rc" (row then column, each 0-7) as a board index;
## 255 means "not a move".
parse_cell : Str -> U64
parse_cell = |ev| {
    bytes = Str.to_utf8(ev)
    if List.len(bytes) == 2 {
        row = digit_at(bytes, 0)
        col = digit_at(bytes, 1)
        if row <= 7 and col <= 7 row * 8 + col else 255
    } else {
        255
    }
}

digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(digit) => if digit >= 48 and digit <= 55 digit.to_u64() - 48 else 255
        Err(_) => 255
    }

## The cell an input names: two digits "rc", or a pointer click on the
## board. 255 means "not a move".
move_of : Str -> U64
move_of = |ev| {
    cell = parse_cell(ev)
    if cell <= 63 cell else click_cell(ev)
}

## A primary click on a board cell plays it. `view` draws board row r as
## surface row r and board column c as surface column c, so a click at
## (c, r) with c <= 7 and r <= 7 names cell r * 8 + c. Only the
## click-classified primary `release` counts: the press before it, drags,
## long presses, other buttons, and clicks off the board (the status line
## included) are not moves.
click_cell : Str -> U64
click_cell = |ev| match RocJson.decode(ev) {
    Ok(doc) => {
        is_release = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release"
        is_click = is_release and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
        x = RocJson.get_number_u64_or(doc, "x", 255)
        y = RocJson.get_number_u64_or(doc, "y", 255)
        if is_click and y <= 7 and x <= 7 y * 8 + x else 255
    }
    Err(_) => 255
}

## A non-negative integer field; 255 when absent or not a U64.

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

## The eight directions as (row step, column step), each offset by one so
## they stay unsigned: 0 is -1, 1 is 0, and 2 is +1.
directions : List({ dr : U64, dc : U64 })
directions = [
    { dr: 0, dc: 0 },
    { dr: 0, dc: 1 },
    { dr: 0, dc: 2 },
    { dr: 1, dc: 0 },
    { dr: 1, dc: 2 },
    { dr: 2, dc: 0 },
    { dr: 2, dc: 1 },
    { dr: 2, dc: 2 },
]

## The opponent pieces `me` would flip in one direction from (row, col):
## the unbroken run of opponent pieces that ends at one of `me`'s pieces.
## A run that reaches an empty cell or the edge flips nothing.
walk : List(U8), U64, U64, U64, U64, U8, List(U64) -> List(U64)
walk = |cells, row, col, dr, dc, me, run| {
    if row + dr == 0 or col + dc == 0 or row + dr > 8 or col + dc > 8 {
        []
    } else {
        next_row = row + dr - 1
        next_col = col + dc - 1
        index = next_row * 8 + next_col
        cell = cell_at(cells, index)
        if cell == me {
            run
        } else if cell == empty_cell {
            []
        } else {
            walk(cells, next_row, next_col, dr, dc, me, List.append(run, index))
        }
    }
}

## Every piece `me` would flip by playing `index`; empty when the cell is
## taken or the move flips nothing, which makes it illegal.
flips : List(U8), U64, U8 -> List(U64)
flips = |cells, index, me|
    if index > 63 or cell_at(cells, index) != empty_cell {
        []
    } else {
        List.fold(
            directions,
            [],
            |found, d| List.concat(found, walk(cells, index / 8, index % 8, d.dr, d.dc, me, [])),
        )
    }

has_move : List(U8), U8 -> Bool
has_move = |cells, me| !List.all(indices(cells), |index| List.len(flips(cells, index, me)) == 0)

set_cells : List(U8), List(U64), U8 -> List(U8)
set_cells = |cells, spots, mark|
    List.fold(
        spots,
        cells,
        |acc, index| match List.set(acc, index, mark) {
            Ok(updated) => updated
            Err(_) => acc
        },
    )

final_winner : List(U8) -> Str
final_winner = |cells| {
    xs = count(cells, x_mark)
    os = count(cells, o_mark)
    if xs > os {
        "X"
    } else if os > xs {
        "O"
    } else {
        "draw"
    }
}

## Eight rows of eight cells, each ending in a newline. Legal moves
## for the side to move show as * so buttons/eyes can find them.
rows_text : Model -> Str
rows_text = |model| {
    cells = Str.to_utf8(model.board)
    legal_moves = tap_choices(model)
    bytes = List.fold(
        List.map_with_index(cells, |cell, index| { cell: if List.contains(legal_moves, index) { 42 } else { cell }, index: index }),
        [],
        |acc, entry| {
            with_cell = List.append(acc, entry.cell)
            if entry.index % 8 == 7 List.append(with_cell, 10) else with_cell
        },
    )
    bytes_to_str(bytes, "")
}

# --- expects ---------------------------------------------------------------

play : List(Str) -> Model
play = |moves| List.fold(moves, init(0), |m, mv| update(m, 1, mv))

expect init(0).board == start_board and List.len(Str.to_utf8(start_board)) == 64
expect view(init(0)) == "--------\n--------\n---*----\n--*OX---\n---XO*--\n----*---\n--------\n--------\nplays=0 X=2 O=2 next=X two players round=1 wins=0-0\nhint=23 (* = legal)  [Solo CPU] [Versus] [Reset]"

# A move flips the line it closes, and the turn passes to the other side.
expect play(["23"]).board == "-------------------X-------XX------XO---------------------------" and play(["23"]).turn == "O"
expect play(["23", "22"]).board == "------------------OX-------OX------XO---------------------------" and play(["23", "22"]).turn == "X"

# X opens with exactly four legal moves; a cell that flips nothing, a taken
# cell, off-board cells and anything that is not a cell are ignored.
expect List.all(["23", "32", "45", "54"], |mv| play([mv]).plays == 1)
expect update(init(0), 1, "24") == init(0)
expect update(init(0), 1, "00") == init(0)
expect update(init(0), 1, "33") == init(0)
expect update(init(0), 1, "38") == init(0)
expect update(init(0), 1, "3") == init(0)
expect update(init(0), 1, "x") == init(0)
expect update(init(0), 1, "{not json") == init(0)

# A player with no legal move is passed over: after X's 23 O plays 02 and
# X has no reply, so O moves again.
pass_game : List(Str)
pass_game = ["23", "22", "54", "13", "03", "04", "11", "02"]

expect play(List.drop_last(pass_game, 1)).turn == "O"
expect {
    passed = play(pass_game)
    passed.turn == "O" and passed.plays == 8 and passed.board == "--OOO----X-O------XX-------XX------XX-------X-------------------"
}
expect play(List.append(pass_game, "20")).turn == "X"

# When neither side can move the game ends; wiping the other side out ends
# it early.
wipeout : Model
wipeout = play(["23", "22", "45", "35", "25", "13", "03", "24", "21"])

expect wipeout.winner == "X" and wipeout.turn == "-" and wipeout.plays == 9
expect wipeout.board == "---X-------X-----XXXXX-----XXX-----XXX--------------------------"
expect update(wipeout, 1, "00") == wipeout

opening : List(Str)
opening = ["23", "22", "54", "13", "03", "04", "11", "02", "20", "00", "31", "21", "53", "41", "35", "24", "25", "14", "40", "46", "51", "61", "45", "55", "62", "26", "27", "12", "64", "42"]

ending : List(Str)
ending = ["47", "63", "56", "74", "15", "67", "36", "16", "65", "57", "66", "75", "30", "32", "77", "60", "06", "05", "10", "37", "52", "01", "72", "07", "71", "76", "73", "50", "17", "70"]

full : Model
full = play(List.concat(opening, ending))

expect full.winner == "X" and full.plays == 60 and full.turn == "-"
expect full.board == "XXXXXXXXXXXXXXXOXXOXOXOOXXXXXOXXXXOXOXXOXXXOOOXOXXOOOXXOXOOOOOOO"
expect Str.contains(view(full), "\nplays=60 X=40 O=24 winner=X") and Str.contains(view(full), "[Next]")
expect update(full, 1, "reset").round == 2 and update(full, 1, "reset").board == start_board and update(full, 1, "reset").wins_x == 1
expect update(full, 1, "  reset\n").round == 2

# Snapshots round-trip, and positions play could not leave restore a new
# game.
expect restore(snapshot(init(0))) == init(0)
expect restore(snapshot(play(pass_game))) == play(pass_game)
expect restore(snapshot(wipeout)) == wipeout
expect restore(snapshot(full)) == full
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect restore(start_board) == init(0)
expect restore("X----------------------------------------------------------------") == init(0)
expect restore("X--OOO----X-O------XX-------XX------XX-------X-------------------") == init(0)
expect restore("-${start_board}") == init(0)
expect restore("?${start_board}") == init(0)

expect Str.contains(records(full), "\"result_kind\":\"match\"")
expect Str.contains(records(full), "\"outcome\":\"X\"")
expect Str.contains(records(full), "\"summary\":\"X wins 40-24 after 60 moves\"")
expect Str.contains(records(play(["23"])), "\"outcome\":\"in_progress\"")

## Pointer clicks: a click release on a cell plays it; the press before it,
## slow releases and clicks off the board leave the game alone.
click_release = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
press_at = "{\"environment\":\"android\",\"event\":\"press\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":3,\"y\":2}"
slow_release = "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":300,\"is_click\":false,\"pointer_id\":0,\"type\":\"pointer\",\"x\":3,\"y\":2}"

expect update(init(0), 1, click_release("3", "2")) == play(["23"])
expect update(init(0), 1, press_at) == init(0)
expect update(init(0), 1, slow_release) == init(0)
expect update(init(0), 1, click_release("3", "8")) == init(0)
expect update(init(0), 1, click_release("8", "3")) == init(0)

# Resume from a mid-game checkpoint and finish with a mix of keyboard and
# pointer moves: the result matches the game played straight through.
expect {
    checkpoint = play(opening)
    restored = restore(snapshot(checkpoint))
    finished = List.fold(
        List.append(List.drop_last(ending, 1), click_release("0", "7")),
        restored,
        |m, mv| update(m, 1, mv),
    )
    restored == checkpoint and finished == full and records(finished) == records(full)
}

# Oracle: legal opening squares from the known positions above.
expect tap_choices(init(0)) == [19, 26, 37, 44]

# Solo: CPU answers every X move, takes corners, snapshot keeps mode,
# and a full solo game reaches a winner with X playing first-legal.
expect {
    solo = update(init(0), 1, "solo")
    after = update(solo, 1, "23")
    solo.cpu and after.plays == 2 and after.turn == "X" and restore(snapshot(after)) == after
    and update(after, 1, "versus").cpu == Bool.False
}
expect {
    end = List.fold(List.repeat("", 70), update(init(0), 1, "solo"), |m, _step|
        if m.winner != "" { m } else {
            moves = tap_choices(m)
            match List.first(moves) {
                Ok(i) => update(m, 1, "${(i / 8).to_str()}${(i % 8).to_str()}")
                Err(_) => m
            }
        })
    end.winner != "" and end.turn == "-" and update(end, 1, "next").plays == 0
    and update(end, 1, "next").cpu
}

# Series: next after a finished board opens round 2 with the win
# tallied, and the deeper CPU still answers in round 2.
expect {
    round2 = update(full, 1, "next")
    solo2 = update(update(round2, 1, "solo"), 1, "23")
    round2.round == 2 and round2.wins_x == 1 and solo2.plays == 2 and solo2.turn == "X"
    and restore(snapshot(solo2)) == solo2
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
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
