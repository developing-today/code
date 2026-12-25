# Harbor Hex is a pure connection-game model on a radius-two axial hex board.
# X joins the west/east q shores; O joins the north/south r shores.
#
# Each tile is a fork channel: a q tile joins its q and r faces, an r tile
# joins r and s, an s tile joins s and q. Adjacent tiles connect only where
# both open the shared face, so routes can turn corners (a straight-only
# tile set made only the r=0 row / q=0 column connectable). A dock counts
# only through a face opening on the matching shore (q faces for X, r for O).
#
# Arcade controls: move with "<cell 1..19> <axis q/r/s>" (e.g. "10 q").
# Words are case-insensitive and also appear verbatim in the view's
# "Buttons: [...]" row: solo/cpu makes the CPU play O and reply inside the
# same update, hotseat/cpu off returns to two players, hint names a best
# move (capped per game, fewer in later rounds, and it lowers the grade),
# undo takes back one ply (both plies against the CPU, also grade-costed),
# next/rematch after a result banks the series tally and deals the next
# round with the other side starting, reset deals a fresh board keeping
# mode, banked series, round, and starter. Invalid input is free: it only
# sets an explanatory note, never the board, turn, or counters.

Cell : {
    q : I64,
    r : I64,
    owner : Str,
    axis : Str,
}

Model : {
    cells : List(Cell),
    turn : Str,
    ply_count : U64,
    moves : List(Str),
    result : Str,
    cpu : Bool,
    wins_x : U64,
    wins_o : U64,
    draws : U64,
    round_no : U64,
    starter : Str,
    hints_used : U64,
    undos : U64,
    note : Str,
}

# One scored candidate placement for hint/CPU: win first, then blocking an
# opponent win, then shortest own route, then longest opponent route, then
# the most central cell (it contests both routes).
Candidate : {
    q : I64,
    r : I64,
    axis : Str,
    token : Str,
    win : Bool,
    blocks : Bool,
    own : U64,
    opp : U64,
    central : I64,
    found : Bool,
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

coordinates : List({ q : I64, r : I64 })
coordinates = [
    { q: -2, r: 0 },
    { q: -2, r: 1 },
    { q: -2, r: 2 },
    { q: -1, r: -1 },
    { q: -1, r: 0 },
    { q: -1, r: 1 },
    { q: -1, r: 2 },
    { q: 0, r: -2 },
    { q: 0, r: -1 },
    { q: 0, r: 0 },
    { q: 0, r: 1 },
    { q: 0, r: 2 },
    { q: 1, r: -2 },
    { q: 1, r: -1 },
    { q: 1, r: 0 },
    { q: 1, r: 1 },
    { q: 2, r: -2 },
    { q: 2, r: -1 },
    { q: 2, r: 0 },
]

initial : Model
initial = {
    cells: List.map(coordinates, |pt| { q: pt.q, r: pt.r, owner: "", axis: "" }),
    turn: "X",
    ply_count: 0,
    moves: [],
    result: "",
    cpu: Bool.False,
    wins_x: 0,
    wins_o: 0,
    draws: 0,
    round_no: 1,
    starter: "X",
    hints_used: 0,
    undos: 0,
    note: "",
}

init : U64 -> Model
init = |_seed| initial

update : Model, U64, Str -> Model
update = |model, _player, event| {
    cmd = normalize(event)
    if cmd == "" {
        { ..model, note: "Type a move like 10 q, or a word: solo hint undo next reset." }
    } else if is_reset_word(cmd) {
        reset_board(model)
    } else if is_solo_word(cmd) {
        set_solo(model)
    } else if is_hotseat_word(cmd) {
        { ..model, cpu: Bool.False, note: "Hotseat: two players." }
    } else if is_hint_word(cmd) {
        give_hint(model)
    } else if is_undo_word(cmd) {
        undo(model)
    } else if is_next_word(cmd) {
        next_game(model)
    } else {
        human_move(model, cmd)
    }
}

# Declared actions: the view's "Buttons: [...]" row labels plus these word
# aliases, so the host default-controls deck, text box, and terminal all
# drive the same commands. Matching is case-insensitive ("[sOlO]", "Cpu Off"
# work) and extra spacing is collapsed before matching, so a label works
# exactly as typed and aliases canonicalise before anything is recorded.
normalize : Str -> Str
normalize = |event|
    Str.join_with(
        List.fold(Str.split_on(event, " "), [], |acc, word| if word == "" { acc } else { List.append(acc, word) }),
        " ",
    )

eq_ci : Str, Str -> Bool
eq_ci = |a, b| eq_ci_bytes(Str.to_utf8(a), Str.to_utf8(b))

eq_ci_bytes : List(U8), List(U8) -> Bool
eq_ci_bytes = |a, b|
    match List.get(a, 0) {
        Ok(x) => match List.get(b, 0) {
            Ok(y) => lower_byte(x) == lower_byte(y) and eq_ci_bytes(List.drop_first(a, 1), List.drop_first(b, 1))
            Err(_) => Bool.False
        }
        Err(_) => List.len(b) == 0
    }

lower_byte : U8 -> U8
lower_byte = |byte| if byte >= 65 and byte <= 90 { byte + 32 } else { byte }

is_word : Str, List(Str) -> Bool
is_word = |cmd, words| List.any(words, |word| eq_ci(cmd, word))

is_reset_word : Str -> Bool
is_reset_word = |cmd| is_word(cmd, ["reset", "[reset]"])

is_solo_word : Str -> Bool
is_solo_word = |cmd| is_word(cmd, ["solo", "[solo]", "cpu", "cpu on"])

is_hotseat_word : Str -> Bool
is_hotseat_word = |cmd| is_word(cmd, ["hotseat", "[hotseat]", "cpu off"])

is_hint_word : Str -> Bool
is_hint_word = |cmd| is_word(cmd, ["hint", "[hint]", "h"])

is_undo_word : Str -> Bool
is_undo_word = |cmd| is_word(cmd, ["undo", "[undo]", "u", "takeback"])

is_next_word : Str -> Bool
is_next_word = |cmd| is_word(cmd, ["next", "[next]", "rematch", "[rematch]", "n"])

# The canonical axis letter for a typed axis, or "" when it is not q/r/s.
canonical_axis : Str -> Str
canonical_axis = |axis|
    if eq_ci(axis, "q") { "q" }
    else if eq_ci(axis, "r") { "r" }
    else if eq_ci(axis, "s") { "s" }
    else { "" }

# A fresh board keeping the setup: mode, banked series, round, and starter.
# Wins are banked into the series tally only when `bank` is set
# (next/rematch), so undoing a result or restoring a snapshot can never
# double-count it; the live tally adds the current result. Hint/undo
# counters are per game and restart with the board.
fresh_board : Model, Bool -> Model
fresh_board = |model, bank| {
    ..initial,
    cpu: model.cpu,
    turn: model.starter,
    starter: model.starter,
    round_no: model.round_no,
    wins_x: model.wins_x + (if bank and model.result == "X" { 1 } else { 0 }),
    wins_o: model.wins_o + (if bank and model.result == "O" { 1 } else { 0 }),
    draws: model.draws + (if bank and model.result == "draw" { 1 } else { 0 }),
}

# Reset keeps the setup (above); in solo with O starting, the CPU opens the
# fresh board inside the same update.
reset_board : Model -> Model
reset_board = |model| {
    fresh = fresh_board(model, Bool.False)
    if fresh.cpu and fresh.turn == "O" {
        cpu_reply(fresh, "Reset. ")
    } else {
        fresh
    }
}

# Hints are capped per game and the cap tightens as rounds escalate, so
# hint-farming cannot play the game for you: 3 in round 1, 2 in round 2,
# 1 from round 3 on.
hint_allowance : Model -> U64
hint_allowance = |model|
    if model.round_no <= 1 { 3 }
    else if model.round_no == 2 { 2 }
    else { 1 }

hints_left : Model -> U64
hints_left = |model|
    if model.hints_used >= hint_allowance(model) { 0 } else { hint_allowance(model) - model.hints_used }

# Winner's grade at a result: hints, undos, and a long game all cost.
# A draw grades C. Empty while the game is live.
grade_label : Model -> Str
grade_label = |model|
    if model.result == "" {
        ""
    } else if model.result == "draw" {
        "C"
    } else {
        extra_plies = if model.ply_count > 9 { model.ply_count - 9 } else { 0 }
        penalty = model.hints_used * 10 + model.undos * 5 + extra_plies * 2
        if penalty <= 10 { "S" }
        else if penalty <= 25 { "A" }
        else if penalty <= 40 { "B" }
        else { "C" }
    }

live_wins : Model, Str -> U64
live_wins = |model, owner|
    (if owner == "X" { model.wins_x } else { model.wins_o })
        + (if model.result == owner { 1 } else { 0 })

live_draws : Model -> U64
live_draws = |model| model.draws + (if model.result == "draw" { 1 } else { 0 })

# Solo is opt-in: hotseat play is unchanged until asked. Switching to solo
# on O's turn makes the CPU move immediately, inside this same update.
set_solo : Model -> Model
set_solo = |model| {
    solo_model = { ..model, cpu: Bool.True, note: "Solo: CPU plays O." }
    if solo_model.result == "" and solo_model.turn == "O" {
        cpu_reply(solo_model, "")
    } else {
        solo_model
    }
}

# A human placement. In solo mode a successful X move is answered by the CPU
# before returning. Every rejection is free (board, turn, and counters
# untouched) and explains itself in the note; extra words are rejected, not
# silently ignored, and the axis canonicalises to lowercase before the move
# is recorded on the tape.
human_move : Model, Str -> Model
human_move = |model, cmd|
    if model.cpu and model.turn == "O" and model.result == "" {
        cpu_reply(model, "")
    } else if model.result != "" {
        { ..model, note: "Game is over — Next for a rematch, Reset for a fresh board." }
    } else {
        match Str.split_on(cmd, " ") {
            [number, axis_word] => match U64.from_str(number) {
                Ok(n) if n >= 1 and n <= 19 => {
                    axis = canonical_axis(axis_word)
                    cell = cell_at_index(model.cells, n - 1)
                    if axis == "" {
                        { ..model, note: "Axis must be q, r, or s — like 10 q." }
                    } else if cell.owner != "" {
                        { ..model, note: "Cell ${n.to_str()} is taken by ${cell.owner}." }
                    } else {
                        placed = move(model, cell.q, cell.r, axis)
                        if model.cpu and placed.result == "" {
                            cpu_reply({ ..placed, note: "" }, "")
                        } else {
                            { ..placed, note: "" }
                        }
                    }
                }
                Ok(_) => { ..model, note: "Cell must be 1-19 — like 10 q." }
                Err(_) => { ..model, note: "Move format is <cell 1-19> <axis q/r/s> — like 10 q." }
            }
            [_] => { ..model, note: "Not understood — move like 10 q, or solo, hint, undo, next, reset." }
            _ => { ..model, note: "Too many words — a move is just <cell> <axis>, like 10 q." }
        }
    }

# Hint names a best move for the side to move. It never touches the board,
# turn, or tally, but it is capped per game (see hint_allowance) and each
# use costs grade; asking after the cap is a free refusal.
give_hint : Model -> Model
give_hint = |model|
    if model.result != "" {
        { ..model, note: "Game over — Next for a rematch." }
    } else if hints_left(model) == 0 {
        { ..model, note: "Hints used up (${hint_allowance(model).to_str()} this game) — play it out." }
    } else {
        opp = other(model.turn)
        cand = best_move(model, model.turn)
        used = model.hints_used + 1
        tally = "hint ${used.to_str()}/${hint_allowance(model).to_str()}"
        if !cand.found {
            { ..model, note: "No legal move to hint." }
        } else if cand.win {
            { ..model, hints_used: used, note: "Hint: play ${cand.token} — winning move! (${tally})" }
        } else if opp_can_win(model, opp) and cand.blocks {
            { ..model, hints_used: used, note: "Hint: play ${cand.token} — blocks ${opp}. (${tally})" }
        } else {
            { ..model, hints_used: used, note: "Hint: play ${cand.token}. (${tally})" }
        }
    }

# Undo replays the move list minus the taken-back plies: one ply in hotseat,
# both plies against the CPU (one if X just ended the game, so it is X to
# move again either way). Mode, banked series, round, starter, and hints
# already spent are kept (undo cannot refund a hint); each undo costs grade.
undo : Model -> Model
undo = |model|
    if List.len(model.moves) == 0 {
        { ..model, note: "Nothing to undo." }
    } else if model.cpu and model.starter == "O" and List.len(model.moves) == 1 {
        { ..model, note: "Nothing to undo — the CPU opened this round." }
    } else {
        drop_count = if model.cpu and model.turn == "X" and List.len(model.moves) >= 2 { 2 } else { 1 }
        keep_count = List.len(model.moves) - drop_count
        base_model = {
            ..initial,
            cpu: model.cpu,
            turn: model.starter,
            starter: model.starter,
            round_no: model.round_no,
            hints_used: model.hints_used,
            wins_x: model.wins_x,
            wins_o: model.wins_o,
            draws: model.draws,
        }
        replayed = List.fold(take_first(model.moves, keep_count), base_model, apply_token)
        { ..replayed, undos: model.undos + 1, note: "Undone." }
    }

take_first : List(a), U64 -> List(a)
take_first = |items, count| take_from(items, count, 0, [])

take_from : List(a), U64, U64, List(a) -> List(a)
take_from = |items, count, index, acc|
    if index >= count {
        acc
    } else {
        match List.get(items, index) {
            Ok(item) => take_from(items, count, index + 1, List.append(acc, item))
            Err(_) => acc
        }
    }

# Next/rematch is the way out of a finished game: bank the result into the
# series tally and deal the next round in the same mode, with the other
# side starting (and fewer hints as rounds climb). In solo with O starting,
# the CPU opens inside this same update.
next_game : Model -> Model
next_game = |model|
    if model.result == "" {
        { ..model, note: "Finish first, Next banks the result." }
    } else {
        fresh = fresh_board(model, Bool.True)
        advanced = {
            ..fresh,
            round_no: model.round_no + 1,
            starter: other(model.starter),
            turn: other(model.starter),
        }
        note_text = "Rematch round ${advanced.round_no.to_str()} — ${advanced.starter} starts, series X ${advanced.wins_x.to_str()}-${advanced.wins_o.to_str()} O."
        if advanced.cpu and advanced.turn == "O" {
            cpu_reply(advanced, "${note_text} ")
        } else {
            { ..advanced, note: note_text }
        }
    }

# Replay one recorded move token (undo/restore). Silent no-op on anything
# invalid; restore's canonical-snapshot comparison rejects such tapes.
apply_token : Model, Str -> Model
apply_token = |model, cmd|
    match Str.split_on(cmd, " ") {
        [number, axis_word] => match U64.from_str(number) {
            Ok(n) if n >= 1 and n <= 19 => {
                cell = cell_at_index(model.cells, n - 1)
                move(model, cell.q, cell.r, canonical_axis(axis_word))
            }
            _ => model
        }
        _ => model
    }

draw_row : Model, I64 -> Str
draw_row = |model, row| {
    cells = List.fold(model.cells, [], |acc, c| if c.r == row { List.append(acc, c) } else { acc })
    Str.join_with(List.map(cells, |c| {
        n = cell_index(c) + 1
        if c.owner != "" { "${c.owner}${c.axis}" }
        else if n < 10 { "0${n.to_str()}" }
        else { n.to_str() }
    }), "  ")
}

view : Model -> Str
view = |model| {
    status = if model.result == "" { "Turn ${model.turn}" }
        else if model.result == "draw" { "Draw — grade ${grade_label(model)}" }
        else { "${model.result} wins! Winner grade ${grade_label(model)}" }
    mode_label = if model.cpu { "Solo, CPU is O" } else { "Hotseat" }
    dist_x = dist_label(route_distance(model, "X"))
    dist_o = dist_label(route_distance(model, "O"))
    score_line = "Route needs: X ${dist_x}  •  O ${dist_o}  •  Series X ${live_wins(model, "X").to_str()}-${live_wins(model, "O").to_str()} O, draws ${live_draws(model).to_str()}  •  Round ${model.round_no.to_str()} (${model.starter} starts)  •  Hints left ${hints_left(model).to_str()}"
    Str.join_with([
        "Harbor Hex  •  ${status}  •  ${model.ply_count.to_str()}/19  •  ${mode_label}",
        "GOAL: X links the west-east shores, O links north-south. Fork tiles turn corners: q joins q+r faces, r joins r+s, s joins s+q.",
        "    ${draw_row(model, -2)}",
        "  ${draw_row(model, -1)}",
        draw_row(model, 0),
        "  ${draw_row(model, 1)}",
        "    ${draw_row(model, 2)}",
        score_line,
        danger_line(model),
        message_line(model),
        buttons_line(model),
        "Move <cell 1-19> <axis>: 10 q    Words: solo hotseat hint undo next rematch reset",
    ], "\n")
}

dist_label : U64 -> Str
dist_label = |dist| if dist >= 99 { "blocked" } else { dist.to_str() }

# Declared controls, state-aware: Next appears only at a result, Undo only
# once a move exists, Hint only while hints remain. Every label works
# exactly as typed (case-insensitively) in the text box and terminal too.
buttons_line : Model -> Str
buttons_line = |model| {
    mode_button = if model.cpu { "[Hotseat]" } else { "[Solo]" }
    if model.result != "" {
        "Buttons: [Next] [Undo] [Reset] ${mode_button}"
    } else if List.len(model.moves) == 0 {
        if hints_left(model) > 0 { "Buttons: ${mode_button} [Hint] [Reset]" } else { "Buttons: ${mode_button} [Reset]" }
    } else if hints_left(model) > 0 {
        "Buttons: ${mode_button} [Hint] [Undo] [Reset]"
    } else {
        "Buttons: ${mode_button} [Undo] [Reset]"
    }
}

# The DANGER line: the opponent completes its route next move unless the
# side to move blocks the completing cell.
danger_line : Model -> Str
danger_line = |model| {
    opp = other(model.turn)
    if model.result != "" {
        "DANGER: none (game over)"
    } else if opp_can_win(model, opp) {
        "DANGER: ${opp} wins next move unless blocked!"
    } else if route_distance(model, opp) >= 99 {
        "DANGER: none — ${opp} route blocked"
    } else {
        "DANGER: none — ${opp} needs ${dist_label(route_distance(model, opp))} more"
    }
}

# The message line: the last note (hint, CPU move, rejection), otherwise
# how routes work; at a result it points at Next/Reset so a finished game
# is never a dead end.
message_line : Model -> Str
message_line = |model|
    if model.result != "" {
        if model.note != "" {
            "${model.note} Next = rematch, Reset = fresh board."
        } else {
            "Game over. Next = rematch (series banked), Reset = fresh board."
        }
    } else if model.note != "" {
        model.note
    } else {
        "Place a fork tile on your route, or block theirs — routes can turn."
    }

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

# Records keep the original fields first; mode, live series tally, route
# needs (-1 when blocked), danger, round, starter, hint/undo counters, and
# grade are additive.
records : Model -> Str
records = |model| {
    mode_name = if model.cpu { "solo" } else { "hotseat" }
    cpu_json = if model.cpu { "true" } else { "false" }
    danger_json = if model.result == "" and opp_can_win(model, other(model.turn)) { "true" } else { "false" }
    "{\"app_id\":\"harbor-hex\",\"moves\":${model.ply_count.to_str()},\"turn\":\"${model.turn}\",\"result\":\"${model.result}\",\"mode\":\"${mode_name}\",\"cpu\":${cpu_json},\"wins_x\":${live_wins(model, "X").to_str()},\"wins_o\":${live_wins(model, "O").to_str()},\"draws\":${live_draws(model).to_str()},\"route_x\":${dist_json(route_distance(model, "X"))},\"route_o\":${dist_json(route_distance(model, "O"))},\"danger\":${danger_json},\"round\":${model.round_no.to_str()},\"starter\":\"${model.starter}\",\"hints_used\":${model.hints_used.to_str()},\"hints_left\":${hints_left(model).to_str()},\"undos\":${model.undos.to_str()},\"grade\":\"${grade_label(model)}\"}"
}

dist_json : U64 -> Str
dist_json = |dist| if dist >= 99 { "-1" } else { dist.to_str() }

wants : Model -> Str
wants = |_model| "{}"

# Snapshot HH3 carries mode, banked series, round, starter, hint/undo
# counters, and note ahead of the move list:
# HH3;<cpu 0|1>;<wins_x>;<wins_o>;<draws>;<round>;<starter>;<hints>;<undos>;<note or ->;<move>;...
# Legacy HH2 (no round/starter/counters) and HH1 (moves only) still restore,
# as round 1 with X starting. Every form is verified by replaying the moves
# and comparing canonical output for that form. Header numbers are capped
# and the note must be one the game itself generates, so a forged snapshot
# cannot mint an unbounded series tally (or overflow one) or arbitrary text.
snapshot : Model -> Str
snapshot = |model| {
    cpu_digit = if model.cpu { "1" } else { "0" }
    note_field = if model.note == "" { "-" } else { model.note }
    header_line = "HH3;${cpu_digit};${model.wins_x.to_str()};${model.wins_o.to_str()};${model.draws.to_str()};${model.round_no.to_str()};${model.starter};${model.hints_used.to_str()};${model.undos.to_str()};${note_field}"
    Str.join_with(List.concat([header_line], model.moves), ";")
}

snapshot_v2 : Model -> Str
snapshot_v2 = |model| {
    cpu_digit = if model.cpu { "1" } else { "0" }
    note_field = if model.note == "" { "-" } else { model.note }
    header_line = "HH2;${cpu_digit};${model.wins_x.to_str()};${model.wins_o.to_str()};${model.draws.to_str()};${note_field}"
    Str.join_with(List.concat([header_line], model.moves), ";")
}

legacy_snapshot : Model -> Str
legacy_snapshot = |model| Str.join_with(List.concat(["HH1"], model.moves), ";")

# Notes the game itself can generate, by prefix. Anything else in a
# snapshot note field is forged and the snapshot restarts.
valid_note : Str -> Bool
valid_note = |note|
    note == ""
        or (List.len(Str.to_utf8(note)) <= 96
            and List.any(
                ["Solo:", "Hotseat:", "Hint:", "Hints used up", "CPU played", "Rematch", "Reset.", "Finish first", "Nothing to undo", "Undone.", "Game over", "Game is over", "No legal move", "Type a move", "Not understood", "Too many words", "Cell must", "Cell ", "Axis must", "Move format"],
                |prefix| Str.starts_with(note, prefix),
            ))

valid_tally : U64 -> Bool
valid_tally = |value| value <= 9999

restore : Str -> Model
restore = |raw|
    if List.len(Str.to_utf8(raw)) > 256 {
        initial
    } else {
        parts = Str.split_on(raw, ";")
        header = part_or(parts, 0, "")
        if header == "HH1" {
            restored = List.fold(List.drop_first(parts, 1), initial, apply_token)
            if legacy_snapshot(restored) == raw { restored } else { initial }
        } else if header == "HH2" {
            base_model = {
                ..initial,
                cpu: part_or(parts, 1, "0") == "1",
                wins_x: parse_u64_or(part_or(parts, 2, "0"), 0),
                wins_o: parse_u64_or(part_or(parts, 3, "0"), 0),
                draws: parse_u64_or(part_or(parts, 4, "0"), 0),
                note: note_from_field(part_or(parts, 5, "-")),
            }
            restored = List.fold(List.drop_first(parts, 6), base_model, apply_token)
            if valid_tally(base_model.wins_x) and valid_tally(base_model.wins_o) and valid_tally(base_model.draws)
                and valid_note(base_model.note) and snapshot_v2(restored) == raw {
                restored
            } else {
                initial
            }
        } else if header == "HH3" {
            starter_field = if part_or(parts, 6, "X") == "O" { "O" } else { "X" }
            base_model = {
                ..initial,
                cpu: part_or(parts, 1, "0") == "1",
                turn: starter_field,
                starter: starter_field,
                wins_x: parse_u64_or(part_or(parts, 2, "0"), 0),
                wins_o: parse_u64_or(part_or(parts, 3, "0"), 0),
                draws: parse_u64_or(part_or(parts, 4, "0"), 0),
                round_no: parse_u64_or(part_or(parts, 5, "1"), 0),
                hints_used: parse_u64_or(part_or(parts, 7, "0"), 0),
                undos: parse_u64_or(part_or(parts, 8, "0"), 0),
                note: note_from_field(part_or(parts, 9, "-")),
            }
            restored = List.fold(List.drop_first(parts, 10), base_model, apply_token)
            if valid_tally(base_model.wins_x) and valid_tally(base_model.wins_o) and valid_tally(base_model.draws)
                and base_model.round_no >= 1 and valid_tally(base_model.round_no)
                and base_model.hints_used <= 3 and base_model.undos <= 999
                and valid_note(base_model.note) and snapshot(restored) == raw {
                restored
            } else {
                initial
            }
        } else {
            initial
        }
    }

part_or : List(Str), U64, Str -> Str
part_or = |parts, index, fallback|
    match List.get(parts, index) {
        Ok(part) => part
        Err(_) => fallback
    }

parse_u64_or : Str, U64 -> U64
parse_u64_or = |text, fallback|
    match U64.from_str(text) {
        Ok(value) => value
        Err(_) => fallback
    }

note_from_field : Str -> Str
note_from_field = |field| if field == "-" { "" } else { field }

## Apply one placement. Invalid coordinates, axes, occupied cells, or a finished
## game are no-ops, which makes retries deterministic.
move : Model, I64, I64, Str -> Model
move = |model, q, r, axis|
    if model.result != "" or !valid_axis(axis) or !valid_coordinate(q, r) or !has_empty_cell(model.cells, q, r) {
        model
    } else {
        owner = model.turn
        next_cells = List.map(model.cells, |cell|
            if cell.q == q and cell.r == r { { ..cell, owner: owner, axis: axis } } else { cell },
        )
        token = "${(index_of(coordinates, q, r, 0) + 1).to_str()} ${axis}"
        placed = { ..model, moves: List.append(model.moves, token), cells: next_cells, turn: other(owner), ply_count: model.ply_count + 1 }
        if has_route(placed, owner) {
            { ..placed, result: owner }
        } else if List.all(placed.cells, |cell| cell.owner != "") {
            { ..placed, result: "draw" }
        } else {
            placed
        }
    }

valid_axis : Str -> Bool
valid_axis = |axis| axis == "q" or axis == "r" or axis == "s"

valid_coordinate : I64, I64 -> Bool
valid_coordinate = |q, r| List.any(coordinates, |pt| pt.q == q and pt.r == r)

has_empty_cell : List(Cell), I64, I64 -> Bool
has_empty_cell = |cells, q, r| List.any(cells, |cell| cell.q == q and cell.r == r and cell.owner == "")

other : Str -> Str
other = |owner| if owner == "X" { "O" } else { "X" }

## Fork tiles turn corners, so route distance is a shortest path over the
## board: the fewest empty cells on any shore-to-shore path where every
## crossing uses a face both tiles open (an empty cell can still choose any
## fork, so it opens every face). Opponent cells are impassable. 99 means
## no path exists. Computed by relaxation rounds over the 19 cells, which
## is exact for these unit costs.
dock_axis : Str -> Str
dock_axis = |owner| if owner == "X" { "q" } else { "r" }

at_shore : Cell, Str, U64 -> Bool
at_shore = |cell, owner, shore|
    if owner == "X" {
        if shore == 0 { cell.q == -2 } else { cell.q == 2 }
    } else if shore == 0 {
        cell.r == -2
    } else {
        cell.r == 2
    }

# A cell can be crossed through `edge_axis` when it is empty (any fork can
# still be laid) or an own tile opening that face.
passable : Cell, Str, Str -> Bool
passable = |cell, owner, edge_axis|
    cell.owner == "" or (cell.owner == owner and tile_faces(cell.axis, edge_axis))

cell_cost : Cell -> U64
cell_cost = |cell| if cell.owner == "" { 1 } else { 0 }

dist_at : List(U64), U64 -> U64
dist_at = |dists, index|
    match List.get(dists, index) {
        Ok(value) => value
        Err(_) => 99
    }

set_at : List(a), U64, a -> List(a)
set_at = |items, index, value|
    List.concat(take_first(items, index), List.concat([value], List.drop_first(items, index + 1)))

route_distance : Model, Str -> U64
route_distance = |model, owner| {
    start_dists = List.map(model.cells, |cell|
        if at_shore(cell, owner, 0) and passable(cell, owner, dock_axis(owner)) {
            cell_cost(cell)
        } else {
            99
        },
    )
    relaxed = relax_rounds(model, owner, start_dists, 19)
    List.fold(model.cells, 99, |best_so_far, cell|
        if at_shore(cell, owner, 1) and passable(cell, owner, dock_axis(owner)) and dist_at(relaxed, cell_index(cell)) < best_so_far {
            dist_at(relaxed, cell_index(cell))
        } else {
            best_so_far
        },
    )
}

relax_rounds : Model, Str, List(U64), U64 -> List(U64)
relax_rounds = |model, owner, dists, rounds_left|
    if rounds_left == 0 {
        dists
    } else {
        relax_rounds(model, owner, relax_once(model, owner, dists), rounds_left - 1)
    }

relax_once : Model, Str, List(U64) -> List(U64)
relax_once = |model, owner, dists|
    List.fold(model.cells, dists, |acc_dists, cell| relax_from(model, owner, acc_dists, cell))

relax_from : Model, Str, List(U64), Cell -> List(U64)
relax_from = |model, owner, dists, cell|
    List.fold(edge_steps, dists, |acc_dists, step| {
        next_q = cell.q + step.dq
        next_r = cell.r + step.dr
        edge_axis = step_axis(step)
        here = dist_at(acc_dists, cell_index(cell))
        if here >= 99 or !valid_coordinate(next_q, next_r) or !passable(cell, owner, edge_axis) {
            acc_dists
        } else {
            neighbor = cell_at_index(model.cells, index_of(coordinates, next_q, next_r, 0))
            neighbor_index = cell_index(neighbor)
            offered = here + cell_cost(neighbor)
            if passable(neighbor, owner, edge_axis) and offered < dist_at(acc_dists, neighbor_index) {
                set_at(acc_dists, neighbor_index, offered)
            } else {
                acc_dists
            }
        }
    })

# The axis of the face crossed by a step: q steps change q only, r steps
# change r only, s steps change both (along the s diagonal).
step_axis : { dq : I64, dr : I64 } -> Str
step_axis = |step|
    if step.dr == 0 { "q" }
    else if step.dq == 0 { "r" }
    else { "s" }

## Exact one-move threat check through the route oracle, used for the DANGER
## warning and for the block-first term in candidate scoring.
opp_can_win : Model, Str -> Bool
opp_can_win = |model, owner|
    List.any(model.cells, |cell|
        cell.owner == ""
            and List.any(["q", "r", "s"], |axis| has_route(place(model, cell.q, cell.r, owner, axis), owner)),
    )

axes_for : Str -> List(Str)
axes_for = |owner| if owner == "X" { ["q", "s", "r"] } else { ["r", "s", "q"] }

empty_candidate : Candidate
empty_candidate = {
    q: 99,
    r: 99,
    axis: "",
    token: "",
    win: Bool.False,
    blocks: Bool.False,
    own: 99,
    opp: 0,
    central: 99,
    found: Bool.False,
}

# Hex distance from the center cell, for the centrality tie-break.
central_of : Cell -> I64
central_of = |cell| {
    q_abs = if cell.q < 0 { -cell.q } else { cell.q }
    r_abs = if cell.r < 0 { -cell.r } else { cell.r }
    s_abs = if cell.q + cell.r < 0 { -(cell.q + cell.r) } else { cell.q + cell.r }
    if q_abs >= r_abs and q_abs >= s_abs { q_abs }
    else if r_abs >= s_abs { r_abs }
    else { s_abs }
}

## Greedy best move for a side: win now, else block the opponent's winning
## move, else best route progress (own distance down, opponent distance up).
## Scan order (cells 1..19, own axis first) breaks remaining ties.
best_move : Model, Str -> Candidate
best_move = |model, owner|
    List.fold(model.cells, empty_candidate, |best_so_far, cell|
        if cell.owner != "" {
            best_so_far
        } else {
            List.fold(axes_for(owner), best_so_far, |inner_best, axis|
                consider(model, owner, cell, axis, inner_best),
            )
        },
    )

consider : Model, Str, Cell, Str, Candidate -> Candidate
consider = |model, owner, cell, axis, best| {
    placed = place(model, cell.q, cell.r, owner, axis)
    cand : Candidate
    cand = {
        q: cell.q,
        r: cell.r,
        axis: axis,
        token: "${(cell_index(cell) + 1).to_str()} ${axis}",
        win: has_route(placed, owner),
        blocks: !opp_can_win(placed, other(owner)),
        own: route_distance(placed, owner),
        opp: route_distance(placed, other(owner)),
        central: central_of(cell),
        found: Bool.True,
    }
    if better(cand, best) { cand } else { best }
}

better : Candidate, Candidate -> Bool
better = |cand, best|
    if !best.found {
        Bool.True
    } else if cand.win and !best.win {
        Bool.True
    } else if (cand.win == best.win) and cand.blocks and !best.blocks {
        Bool.True
    } else if (cand.win == best.win) and (cand.blocks == best.blocks) and cand.own < best.own {
        Bool.True
    } else if (cand.win == best.win) and (cand.blocks == best.blocks) and (cand.own == best.own) and cand.opp > best.opp {
        Bool.True
    } else if (cand.win == best.win) and (cand.blocks == best.blocks) and (cand.own == best.own) and (cand.opp == best.opp) and cand.central < best.central {
        Bool.True
    } else {
        Bool.False
    }

## The CPU plays O with the same greedy scoring as hint. `prefix` carries
## context the move should not erase (a rematch or reset that it opens).
cpu_reply : Model, Str -> Model
cpu_reply = |model, prefix|
    if !model.cpu or model.result != "" or model.turn != "O" {
        model
    } else {
        cand = best_move(model, "O")
        if !cand.found {
            model
        } else {
            placed = move(model, cand.q, cand.r, cand.axis)
            if placed.result == "O" {
                { ..placed, note: "${prefix}CPU played ${cand.token} — CPU wins!" }
            } else if placed.result == "draw" {
                { ..placed, note: "${prefix}CPU played ${cand.token} — draw." }
            } else {
                { ..placed, note: "${prefix}CPU played ${cand.token}." }
            }
        }
    }

## A fork tile opens two of the three face axes: q opens q+r, r opens r+s,
## s opens s+q. Edge indices follow (+q, +s, -r, -q, -s, +r) around each
## hex, so q faces are edges 0/3, s faces 1/4, and r faces 2/5.
tile_faces : Str, Str -> Bool
tile_faces = |tile, edge_axis|
    (tile == "q" and (edge_axis == "q" or edge_axis == "r"))
        or (tile == "r" and (edge_axis == "r" or edge_axis == "s"))
        or (tile == "s" and (edge_axis == "s" or edge_axis == "q"))

axis_faces : Str, U64 -> Bool
axis_faces = |axis, edge|
    if edge == 0 or edge == 3 { tile_faces(axis, "q") }
    else if edge == 1 or edge == 4 { tile_faces(axis, "s") }
    else { tile_faces(axis, "r") }

edge_steps : List({ dq : I64, dr : I64 })
edge_steps = [
    { dq: 1, dr: 0 },
    { dq: 1, dr: -1 },
    { dq: 0, dr: -1 },
    { dq: -1, dr: 0 },
    { dq: -1, dr: 1 },
    { dq: 0, dr: 1 },
]

## A dock is reached only through a fork face opening out of the matching
## shore: q faces on the west/east shores for X, r faces north/south for O.
at_dock : Cell, Str, U64 -> Bool
at_dock = |cell, owner, dock|
    cell.owner == owner and at_shore(cell, owner, dock) and tile_faces(cell.axis, dock_axis(owner))

## The game oracle explores the connected channel component from every cell on
## the first dock and succeeds only if that component reaches the second dock.
has_route : Model, Str -> Bool
has_route = |model, owner| {
    starts = keep_oks(List.map(model.cells, |cell| if at_dock(cell, owner, 0) { Ok(cell_index(cell)) } else { Err({}) }))
    search_route(model.cells, owner, starts, [])
}

cell_index : Cell -> U64
cell_index = |cell| index_of(coordinates, cell.q, cell.r, 0)

index_of : List({ q : I64, r : I64 }), I64, I64, U64 -> U64
index_of = |points, q, r, index|
    match List.get(points, index) {
        Ok(pt) => if pt.q == q and pt.r == r { index } else { index_of(points, q, r, index + 1) }
        Err(_) => 0
    }

cell_at_index : List(Cell), U64 -> Cell
cell_at_index = |cells, index|
    match List.get(cells, index) {
        Ok(cell) => cell
        Err(_) => { q: 99, r: 99, owner: "", axis: "" }
    }

search_route : List(Cell), Str, List(U64), List(U64) -> Bool
search_route = |cells, owner, pending, visited|
    match List.get(pending, 0) {
        Err(_) => Bool.False
        Ok(index) => {
            rest = List.drop_first(pending, 1)
            if seen_index(visited, index) {
                search_route(cells, owner, rest, visited)
            } else {
                cell = cell_at_index(cells, index)
                if at_dock(cell, owner, 1) {
                    Bool.True
                } else {
                    neighbors = keep_oks(List.map(edge_steps, |step|
                        if axis_faces(cell.axis, edge_index(step)) {
                            next = find_cell(cells, cell.q + step.dq, cell.r + step.dr)
                            match next {
                                Ok(other_cell) =>
                                    if other_cell.owner == owner and axis_faces(other_cell.axis, opposite_edge(step)) {
                                        Ok(cell_index(other_cell))
                                    } else { Err({}) }
                                Err(_) => Err({})
                            }
                        } else { Err({}) },
                    ))
                    search_route(cells, owner, List.concat(rest, neighbors), List.append(visited, index))
                }
            }
        }
    }

find_cell : List(Cell), I64, I64 -> Try(Cell, {})
find_cell = |cells, q, r| find_cell_from(cells, q, r, 0)

find_cell_from : List(Cell), I64, I64, U64 -> Try(Cell, {})
find_cell_from = |cells, q, r, index|
    match List.get(cells, index) {
        Ok(cell) => if cell.q == q and cell.r == r { Ok(cell) } else { find_cell_from(cells, q, r, index + 1) }
        Err(_) => Err({})
    }

seen_index : List(U64), U64 -> Bool
seen_index = |seen, index| List.any(seen, |item| item == index)

edge_index : { dq : I64, dr : I64 } -> U64
edge_index = |step|
    if step.dq == 1 and step.dr == 0 { 0 }
    else if step.dq == 1 and step.dr == -1 { 1 }
    else if step.dq == 0 and step.dr == -1 { 2 }
    else if step.dq == -1 and step.dr == 0 { 3 }
    else if step.dq == -1 and step.dr == 1 { 4 }
    else { 5 }

opposite_edge : { dq : I64, dr : I64 } -> U64
opposite_edge = |step| (edge_index(step) + 3) % 6

## The test oracle intentionally uses a separate BFS over coordinate neighbors;
## it does not call the game's route traversal helpers.
bfs_oracle : Model, Str -> Bool
bfs_oracle = |model, owner| {
    starts = keep_oks(List.map(model.cells, |cell| if oracle_dock(cell, owner, 0) { Ok(cell_index(cell)) } else { Err({}) }))
    bfs_visit(model, owner, starts, [])
}

oracle_dock : Cell, Str, U64 -> Bool
oracle_dock = |cell, owner, dock|
    if cell.owner != owner { Bool.False }
    else if owner == "X" and dock == 0 { cell.q == -2 and (cell.axis == "q" or cell.axis == "s") }
    else if owner == "X" and dock == 1 { cell.q == 2 and (cell.axis == "q" or cell.axis == "s") }
    else if owner == "O" and dock == 0 { cell.r == -2 and (cell.axis == "r" or cell.axis == "q") }
    else if owner == "O" and dock == 1 { cell.r == 2 and (cell.axis == "r" or cell.axis == "q") }
    else { Bool.False }

reference_edges : List({ dq : I64, dr : I64, from_edge : U64, to_edge : U64 })
reference_edges = [
    { dq: 1, dr: 0, from_edge: 0, to_edge: 3 },
    { dq: 1, dr: -1, from_edge: 1, to_edge: 4 },
    { dq: 0, dr: -1, from_edge: 2, to_edge: 5 },
    { dq: -1, dr: 0, from_edge: 3, to_edge: 0 },
    { dq: -1, dr: 1, from_edge: 4, to_edge: 1 },
    { dq: 0, dr: 1, from_edge: 5, to_edge: 2 },
]

oracle_faces : Str, U64 -> Bool
oracle_faces = |axis, edge|
    (axis == "q" and (edge == 0 or edge == 3 or edge == 2 or edge == 5))
        or (axis == "r" and (edge == 2 or edge == 5 or edge == 1 or edge == 4))
        or (axis == "s" and (edge == 1 or edge == 4 or edge == 0 or edge == 3))

bfs_visit : Model, Str, List(U64), List(U64) -> Bool
bfs_visit = |model, owner, pending, seen|
    match List.get(pending, 0) {
        Err(_) => Bool.False
        Ok(index) => {
            next_pending = List.drop_first(pending, 1)
            if seen_index(seen, index) {
                bfs_visit(model, owner, next_pending, seen)
            } else {
                cell = cell_at_index(model.cells, index)
                if oracle_dock(cell, owner, 1) {
                    Bool.True
                } else {
                    next_seen = List.append(seen, index)
                    candidates = keep_oks(List.map(reference_edges, |step| {
                        next = find_cell(model.cells, cell.q + step.dq, cell.r + step.dr)
                        match next {
                            Ok(other_cell) =>
                                if cell.owner == owner and other_cell.owner == owner and oracle_faces(cell.axis, step.from_edge) and oracle_faces(other_cell.axis, step.to_edge) {
                                    Ok(cell_index(other_cell))
                                } else { Err({}) }
                            Err(_) => Err({})
                        }
                    }))
                    bfs_visit(model, owner, List.concat(next_pending, candidates), next_seen)
                }
            }
        }
    }

keep_oks : List(Try(a, e)) -> List(a)
keep_oks = |items| List.fold(items, [], |acc, item| match item {
    Ok(value) => List.append(acc, value)
    Err(_) => acc
})

place : Model, I64, I64, Str, Str -> Model
place = |model, q, r, owner, axis|
    { ..model, cells: List.map(model.cells, |cell| if cell.q == q and cell.r == r { { ..cell, owner: owner, axis: axis } } else { cell }) }

row_q : Model, Str -> Model
row_q = |model, owner|
    List.fold([-2, -1, 0, 1, 2], model, |acc, q| place(acc, q, 0, owner, "q"))

row_r : Model, Str -> Model
row_r = |model, owner|
    List.fold([-2, -1, 0, 1, 2], model, |acc, r| place(acc, 0, r, owner, "r"))

## Named geometry test: the radius-two board has exactly nineteen valid cells.
expect List.len(initial.cells) == 19 and valid_coordinate(2, 0) and !valid_coordinate(2, 1)

## Named oracle test: O connects its north/south docks on the r axis.
expect {
    model = row_r(initial, "O")
    has_route(model, "O") == Bool.True and bfs_oracle(model, "O") == Bool.True
}

## Named oracle test: a lone west dock does not win.
expect {
    model = place(initial, -2, 0, "X", "q")
    has_route(model, "X") == Bool.False and bfs_oracle(model, "X") == Bool.False
}

## Named oracle test: matching channel ends connect both X docks.
expect {
    model = row_q(initial, "X")
    has_route(model, "X") == Bool.True and bfs_oracle(model, "X") == Bool.True
}

## Named oracle test: adjacent cells do not connect through a closed face.
## An r fork at the center opens r+s only, so the q row is broken there
## (an s fork would open q and complete it).
expect {
    model = place(row_q(initial, "X"), 0, 0, "X", "r")
    has_route(model, "X") == Bool.False and bfs_oracle(model, "X") == Bool.False
        and has_route(place(row_q(initial, "X"), 0, 0, "X", "s"), "X") == Bool.True
}

## Named oracle test: an opponent-owned center interrupts the route.
expect {
    model = place(row_q(initial, "X"), 0, 0, "O", "q")
    has_route(model, "X") == Bool.False and bfs_oracle(model, "X") == Bool.False
}

## Named transition test: invalid coordinates, axes, occupied moves, and moves
## after a terminal result leave the entire model unchanged.
expect {
    occupied = move(initial, -2, 0, "q")
    move(initial, 9, 9, "q") == initial
        and move(initial, -2, 0, "bad") == initial
        and move(occupied, -2, 0, "r") == occupied
        and move({ ..occupied, result: "X" }, 0, 0, "q") == { ..occupied, result: "X" }
}

## Named transition test: the full-board draw is checked with the route oracle.
expect {
    almost_full = List.map(initial.cells, |cell|
        if cell.q == 2 and cell.r == 0 { cell } else { { ..cell, owner: "X", axis: "r" } },
    )
    model = { ..initial, cells: almost_full }
    finished = move(model, 2, 0, "r")
    finished.result == "draw" and finished.ply_count == 1 and bfs_oracle(finished, "X") == Bool.False
}

## A successful move increments ply exactly once and the same replay is stable.
expect {
    moves = [{ q: -2, r: 0, axis: "q" }, { q: 0, r: -2, axis: "r" }, { q: -1, r: 0, axis: "q" }, { q: 0, r: -1, axis: "r" }]
    replay = List.fold(moves, initial, |model, item| move(model, item.q, item.r, item.axis))
    replay == List.fold(moves, initial, |model, item| move(model, item.q, item.r, item.axis))
        and replay.ply_count == 4
}

expect {
    won = restore("HH1;1 q;2 s;5 q;3 s;10 q;4 s;15 q;6 s;19 q")
    after = update(won, 1, "12 r")
    won.result == "X" and won.ply_count == 9 and restore(snapshot(won)) == won
        and after.ply_count == 9 and after.result == "X" and after.moves == won.moves
        and Str.contains(after.note, "Game is over")
        and update(won, 1, "reset") == initial
        and restore("HH1;1 q;1 q") == initial
}

## Solo is opt-in and the CPU (O) replies inside the same update, blocking
## the west-dock opening at 5 r (it lengthens X's detour most); toggling
## solo on O's turn moves at once, and hotseat/cpu off hand O back to a
## human with no auto-reply.
expect {
    after_x = update(update(initial, 1, "solo"), 1, "1 q")
    toggled = update(update(initial, 1, "1 q"), 1, "solo")
    back = update(after_x, 1, "hotseat")
    manual = update(back, 1, "2 q")
    after_x.cpu and after_x.ply_count == 2 and after_x.turn == "X"
        and cell_at_index(after_x.cells, 4).owner == "O"
        and Str.contains(after_x.note, "CPU played 5 r")
        and toggled.ply_count == 2 and cell_at_index(toggled.cells, 4).owner == "O"
        and !back.cpu and !(update(after_x, 1, "cpu off").cpu)
        and manual.ply_count == 3 and manual.turn == "O"
}

## A scripted solo game played to completion is a loss: X wastes moves on
## the west cells while the CPU builds a turning route and completes it.
## Next banks the CPU win and deals round 2 with O starting, so the CPU
## opens the rematch (center) inside the same update.
expect {
    solo_start = update(initial, 1, "solo")
    scripted = List.fold(["1 q", "2 q", "3 q", "4 q", "19 q"], solo_start, |acc_model, token|
        update(acc_model, 1, token),
    )
    rematch = update(scripted, 1, "next")
    scripted.result == "O" and scripted.ply_count == 10 and scripted.turn == "X"
        and grade_label(scripted) == "S"
        and rematch.cpu and rematch.result == "" and rematch.wins_o == 1
        and rematch.round_no == 2 and rematch.starter == "O" and rematch.turn == "X"
        and rematch.ply_count == 1 and rematch.moves == ["10 r"]
        and cell_at_index(rematch.cells, 9).owner == "O"
        and Str.contains(rematch.note, "Rematch round 2")
        and update(rematch, 1, "undo").ply_count == 1
        and Str.contains(update(rematch, 1, "undo").note, "Nothing to undo")
        and restore(snapshot(rematch)) == rematch
}

## Hint names a legal best move (the center on q at the start) with board,
## turn, and move list untouched, but it is capped: the fourth ask in round
## 1 is refused and the counter does not move.
expect {
    hinted = update(initial, 1, "hint")
    farmed = List.fold(["hint", "hint", "hint", "hint"], initial, |acc_model, token|
        update(acc_model, 1, token),
    )
    hinted.ply_count == 0 and hinted.moves == [] and hinted.turn == "X"
        and hinted.cells == initial.cells and hinted.hints_used == 1
        and Str.contains(hinted.note, "10 q")
        and update(initial, 1, "10 q").ply_count == 1
        and farmed.hints_used == 3 and farmed.ply_count == 0
        and Str.contains(farmed.note, "Hints used up")
        and hints_left(farmed) == 0
}

## DANGER shows when O is one move from its route, and hint names the block.
expect {
    threatened = restore("HH1;1 q;8 r;2 q;9 r;3 q;11 r;19 q;12 r")
    hinted = update(threatened, 1, "hint")
    blocked = update(threatened, 1, "10 q")
    threatened.turn == "X" and Str.contains(view(threatened), "DANGER: O wins next move")
        and Str.contains(hinted.note, "10 q") and Str.contains(hinted.note, "blocks O")
        and !opp_can_win(blocked, "O") and route_distance(blocked, "O") == 3
}

## Undo takes back one ply in hotseat and both plies against the CPU, and
## reopens a finished game. The board rewinds but the undo counter (grade
## cost) and spent hints do not.
expect {
    two = update(update(initial, 1, "1 q"), 1, "8 r")
    one = update(two, 1, "undo")
    emptied = update(one, 1, "undo")
    solo_after = update(update(initial, 1, "solo"), 1, "1 q")
    solo_undone = update(solo_after, 1, "undo")
    won = restore("HH1;1 q;2 s;5 q;3 s;10 q;4 s;15 q;6 s;19 q")
    unwon = update(won, 1, "undo")
    one.ply_count == 1 and one.turn == "O" and one.moves == ["1 q"] and one.undos == 1
        and emptied.ply_count == 0 and emptied.moves == [] and emptied.cells == initial.cells
        and emptied.undos == 2 and Str.contains(emptied.note, "Undone")
        and solo_undone.cpu and solo_undone.ply_count == 0 and solo_undone.moves == []
        and solo_undone.cells == initial.cells and solo_undone.undos == 1
        and unwon.result == "" and unwon.ply_count == 8
        and Str.contains(update(initial, 1, "undo").note, "Nothing to undo")
}

## Next/rematch after a result banks the series, keeps the mode, and
## escalates: round 2 with O starting and a tighter hint cap. Next mid-game
## is refused, and reset keeps mode, banked series, round, and starter.
expect {
    won = restore("HH1;1 q;2 s;5 q;3 s;10 q;4 s;15 q;6 s;19 q")
    rematch = update(won, 1, "next")
    reset_rematch = update(rematch, 1, "reset")
    started = update(initial, 1, "10 q")
    refused = update(started, 1, "next")
    solo_game = update(update(initial, 1, "solo"), 1, "1 q")
    reset_solo = update(solo_game, 1, "reset")
    rematch.ply_count == 0 and rematch.result == "" and rematch.wins_x == 1 and !rematch.cpu
        and rematch.round_no == 2 and rematch.starter == "O" and rematch.turn == "O"
        and hint_allowance(rematch) == 2
        and update(won, 1, "rematch") == rematch
        and reset_rematch.wins_x == 1 and reset_rematch.round_no == 2
        and reset_rematch.starter == "O" and reset_rematch.turn == "O"
        and refused.ply_count == 1 and refused.moves == started.moves
        and Str.contains(refused.note, "Finish first")
        and reset_solo.cpu and reset_solo.ply_count == 0 and reset_solo.wins_o == 0
        and reset_solo.round_no == 1 and reset_solo.turn == "X"
}

## Legacy HH1 and HH2 snapshots still restore (round 1, X starts), HH3
## round-trips mode/series/round/counters/note, and forged headers restart:
## unbounded tallies, invented notes, and out-of-range counters are refused.
expect {
    legacy = restore("HH1;1 q;8 r")
    solo_after = update(update(initial, 1, "solo"), 1, "1 q")
    carried = restore("HH2;1;2;3;1;-")
    legacy.ply_count == 2 and legacy.turn == "X" and !legacy.cpu and legacy.wins_x == 0
        and legacy.round_no == 1 and legacy.starter == "X"
        and Str.contains(snapshot(legacy), "HH3;0;0;0;0;1;X;0;0;-;1 q;8 r")
        and restore(snapshot(legacy)) == legacy
        and restore(snapshot(solo_after)) == solo_after
        and carried.cpu and carried.wins_x == 2 and carried.wins_o == 3 and carried.draws == 1
        and restore("HH2;9;0;0;0;-") == initial
        and restore("HH2;0;10000;0;0;-") == initial
        and restore("HH2;0;0;0;0;You win") == initial
        and restore("HH3;0;0;0;0;0;X;0;0;-") == initial
        and restore("HH3;0;0;0;0;1;Z;0;0;-") == initial
        and restore("HH3;0;0;0;0;1;X;9;0;-") == initial
}

## CPU greed: it blocks X's winning move, and takes its own win when offered.
expect {
    block_pos = restore("HH1;1 q;2 s;5 q;3 s;15 q;6 s;19 q")
    blocked = update(block_pos, 1, "solo")
    win_pos = restore("HH1;1 q;8 r;2 q;9 r;3 q;11 r;19 q;12 r;6 s")
    cpu_won = update(win_pos, 1, "cpu")
    blocked.ply_count == 8 and blocked.result == ""
        and cell_at_index(blocked.cells, 9).owner == "O"
        and cell_at_index(blocked.cells, 9).axis == "r"
        and cpu_won.result == "O" and cpu_won.ply_count == 10
}

## Declared buttons are state-aware and every label works exactly as typed;
## the view carries GOAL/DANGER lines and live route needs, and records
## carry the additive fields.
expect {
    started = update(initial, 1, "10 q")
    won = restore("HH1;1 q;2 s;5 q;3 s;10 q;4 s;15 q;6 s;19 q")
    Str.contains(view(initial), "Buttons: [Solo] [Hint] [Reset]")
        and !Str.contains(view(initial), "[Undo]") and !Str.contains(view(initial), "[Next]")
        and Str.contains(view(started), "Buttons: [Solo] [Hint] [Undo] [Reset]")
        and Str.contains(view(won), "Buttons: [Next] [Undo] [Reset] [Solo]")
        and Str.contains(view(update(initial, 1, "solo")), "[Hotseat]")
        and Str.contains(view(initial), "GOAL: X links the west-east shores")
        and Str.contains(view(initial), "DANGER: none")
        and Str.contains(view(initial), "Route needs: X 5")
        and update(initial, 1, "[Solo]") == update(initial, 1, "solo")
        and update(initial, 1, "[Hint]") == update(initial, 1, "hint")
        and update(started, 1, "[Undo]").ply_count == 0
        and update(won, 1, "[Next]").round_no == 2
        and update(started, 1, "[Reset]").ply_count == 0
        and Str.contains(records(update(initial, 1, "solo")), "\"mode\":\"solo\"")
        and Str.contains(records(initial), "\"route_x\":5")
        and Str.contains(records(initial), "\"danger\":false")
        and Str.contains(records(initial), "\"round\":1")
        and Str.contains(records(won), "\"grade\":\"S\"")
}

## Routes turn corners: X wins along the r=1 row and down through 16 s to
## the east dock, a route the old straight-only geometry could not connect.
## Played to completion through update, and the oracle agrees.
expect {
    played = List.fold(["2 s", "8 r", "6 q", "9 r", "11 q", "12 r", "16 s", "3 s", "19 s"], initial, |acc_model, token|
        update(acc_model, 1, token),
    )
    played.result == "X" and played.ply_count == 9
        and has_route(played, "X") and bfs_oracle(played, "X")
        and route_distance(played, "X") == 0
}

## Both results are reachable in hotseat played to completion: X down the
## row, O down the column, each graded.
expect {
    x_won = List.fold(["1 q", "2 s", "5 q", "3 s", "10 q", "4 s", "15 q", "6 s", "19 q"], initial, |acc_model, token|
        update(acc_model, 1, token),
    )
    o_won = List.fold(["1 q", "8 r", "2 q", "9 r", "3 q", "11 r", "19 q", "12 r", "6 s", "10 r"], initial, |acc_model, token|
        update(acc_model, 1, token),
    )
    x_won.result == "X" and grade_label(x_won) == "S"
        and o_won.result == "O" and o_won.ply_count == 10 and grade_label(o_won) == "S"
        and Str.contains(view(o_won), "O wins! Winner grade S")
}

## A full board with no route is a draw, played to completion.
expect {
    drawn = List.fold(
        ["12 q", "3 s", "19 r", "18 q", "8 s", "7 q", "17 q", "4 s", "1 s", "10 s", "6 q", "15 s", "9 s", "14 r", "16 q", "2 q", "13 q", "5 s", "11 q"],
        initial,
        |acc_model, token| update(acc_model, 1, token),
    )
    drawn.result == "draw" and drawn.ply_count == 19 and grade_label(drawn) == "C"
        and !has_route(drawn, "X") and !has_route(drawn, "O")
        and Str.contains(view(drawn), "Buttons: [Next]")
}

## Invalid input is free and explained, extra words are rejected rather
## than ignored, and case/spacing canonicalise before recording.
expect {
    started = update(initial, 1, "10 q")
    occupied = update(started, 1, "10 r")
    upper = update(initial, 1, " 10   Q ")
    update(initial, 1, "").ply_count == 0
        and Str.contains(update(initial, 1, "").note, "Type a move")
        and Str.contains(update(initial, 1, "banana").note, "Not understood")
        and Str.contains(update(initial, 1, "10").note, "Not understood")
        and Str.contains(update(initial, 1, "10 x").note, "Axis must be")
        and Str.contains(update(initial, 1, "20 q").note, "Cell must be 1-19")
        and Str.contains(update(initial, 1, "0 q").note, "Cell must be 1-19")
        and Str.contains(update(initial, 1, "q 10").note, "Move format")
        and Str.contains(update(initial, 1, "10 q extra").note, "Too many words")
        and Str.contains(update(initial, 1, "hint please").note, "Move format")
        and occupied.ply_count == 1 and occupied.turn == "O" and occupied.moves == started.moves
        and Str.contains(occupied.note, "Cell 10 is taken by X")
        and upper.moves == ["10 q"] and upper == started
        and update(initial, 1, "SoLo") == update(initial, 1, "solo")
        and update(initial, 1, "[sOlO]") == update(initial, 1, "solo")
        and !(update(update(initial, 1, "solo"), 1, "CPU   OFF").cpu)
        and update(initial, 1, "HINT").hints_used == 1
}

## Grade costs: the same win with three hints and an undo grades below the
## clean win, and hints spent survive an undo.
expect {
    assisted_start = List.fold(["hint", "hint", "hint", "1 q", "undo", "1 q"], initial, |acc_model, token|
        update(acc_model, 1, token),
    )
    assisted = List.fold(["2 s", "5 q", "3 s", "10 q", "4 s", "15 q", "6 s", "19 q"], assisted_start, |acc_model, token|
        update(acc_model, 1, token),
    )
    assisted.result == "X" and assisted.hints_used == 3 and assisted.undos == 1
        and grade_label(assisted) == "B"
        and Str.contains(records(assisted), "\"grade\":\"B\"")
}
