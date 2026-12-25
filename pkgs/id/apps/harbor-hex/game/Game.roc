# Harbor Hex is a pure connection-game model on a radius-two axial hex board.
# X joins the west/east q shores; O joins the north/south r shores.
#
# Arcade controls: move with "<cell 1..19> <axis q/r/s>" (e.g. "10 q").
# Words (also the [Button] row in the view): solo/cpu makes the CPU play O
# and reply inside the same update, hotseat/cpu off returns to two players,
# hint names a best move for the side to move (free, no score cost), undo
# takes back one ply (both plies against the CPU), next/rematch after a
# result banks the series tally and deals a fresh board in the same mode,
# reset deals a fresh board keeping mode and banked series.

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
    note : Str,
}

# One scored candidate placement for hint/CPU: win first, then blocking an
# opponent win, then shortest own route, then longest opponent route.
Candidate : {
    q : I64,
    r : I64,
    axis : Str,
    token : Str,
    win : Bool,
    blocks : Bool,
    own : U64,
    opp : U64,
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
    note: "",
}

init : U64 -> Model
init = |_seed| initial

update : Model, U64, Str -> Model
update = |model, _player, event| {
    cmd = Str.trim(event)
    if is_reset_word(cmd) {
        fresh_board(model, Bool.False)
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

# Declared actions: the view button row plus these word aliases, so the host
# default-controls deck, text box, and terminal all drive the same words.
is_word : Str, List(Str) -> Bool
is_word = |cmd, words| List.any(words, |word| word == cmd)

is_reset_word : Str -> Bool
is_reset_word = |cmd| is_word(cmd, ["reset", "Reset", "RESET", "[Reset]", "[reset]"])

is_solo_word : Str -> Bool
is_solo_word = |cmd| is_word(cmd, ["solo", "Solo", "SOLO", "[Solo]", "[solo]", "cpu", "CPU", "cpu on"])

is_hotseat_word : Str -> Bool
is_hotseat_word = |cmd| is_word(cmd, ["hotseat", "Hotseat", "HOTSEAT", "[Hotseat]", "[hotseat]", "cpu off"])

is_hint_word : Str -> Bool
is_hint_word = |cmd| is_word(cmd, ["hint", "Hint", "HINT", "[Hint]", "[hint]", "h"])

is_undo_word : Str -> Bool
is_undo_word = |cmd| is_word(cmd, ["undo", "Undo", "UNDO", "[Undo]", "[undo]", "u", "takeback"])

is_next_word : Str -> Bool
is_next_word = |cmd| is_word(cmd, ["next", "Next", "NEXT", "[Next]", "[next]", "rematch", "Rematch", "n"])

# A fresh board in the same mode. Wins are banked into the series tally only
# when `bank` is set (next/rematch), so undoing a result or restoring a
# snapshot can never double-count it; the live tally adds the current result.
fresh_board : Model, Bool -> Model
fresh_board = |model, bank| {
    ..initial,
    cpu: model.cpu,
    wins_x: model.wins_x + (if bank and model.result == "X" { 1 } else { 0 }),
    wins_o: model.wins_o + (if bank and model.result == "O" { 1 } else { 0 }),
    draws: model.draws + (if bank and model.result == "draw" { 1 } else { 0 }),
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
        cpu_reply(solo_model)
    } else {
        solo_model
    }
}

# A human placement. In solo mode a successful X move is answered by the CPU
# before returning; an invalid move leaves the whole model unchanged.
human_move : Model, Str -> Model
human_move = |model, cmd|
    if model.cpu and model.turn == "O" and model.result == "" {
        cpu_reply(model)
    } else {
        placed = apply_token(model, cmd)
        if placed.ply_count == model.ply_count {
            model
        } else if model.cpu and placed.result == "" {
            cpu_reply({ ..placed, note: "" })
        } else {
            { ..placed, note: "" }
        }
    }

# Hint is free: it only sets the note, never the board, turn, or tally.
give_hint : Model -> Model
give_hint = |model|
    if model.result != "" {
        { ..model, note: "Game over." }
    } else {
        opp = other(model.turn)
        cand = best_move(model, model.turn)
        if !cand.found {
            { ..model, note: "No legal move to hint." }
        } else if cand.win {
            { ..model, note: "Hint: play ${cand.token} — winning move!" }
        } else if opp_can_win(model, opp) and cand.blocks {
            { ..model, note: "Hint: play ${cand.token} — blocks ${opp}." }
        } else {
            { ..model, note: "Hint: play ${cand.token} (free)." }
        }
    }

# Undo replays the move list minus the taken-back plies: one ply in hotseat,
# both plies against the CPU (one if X just ended the game, so it is X to
# move again either way). Mode and banked series are kept.
undo : Model -> Model
undo = |model|
    if List.len(model.moves) == 0 {
        { ..model, note: "Nothing to undo." }
    } else {
        drop_count = if model.cpu and model.turn == "X" and List.len(model.moves) >= 2 { 2 } else { 1 }
        keep_count = List.len(model.moves) - drop_count
        base_model = {
            ..initial,
            cpu: model.cpu,
            wins_x: model.wins_x,
            wins_o: model.wins_o,
            draws: model.draws,
        }
        List.fold(take_first(model.moves, keep_count), base_model, apply_token)
    }

take_first : List(Str), U64 -> List(Str)
take_first = |moves, count| take_from(moves, count, 0, [])

take_from : List(Str), U64, U64, List(Str) -> List(Str)
take_from = |moves, count, index, acc|
    if index >= count {
        acc
    } else {
        match List.get(moves, index) {
            Ok(token) => take_from(moves, count, index + 1, List.append(acc, token))
            Err(_) => acc
        }
    }

# Next/rematch is the way out of a finished game: bank the result into the
# series tally and deal a fresh board in the same mode.
next_game : Model -> Model
next_game = |model|
    if model.result == "" {
        { ..model, note: "Finish first, Next banks the result." }
    } else {
        fresh = fresh_board(model, Bool.True)
        { ..fresh, note: "Rematch — series X ${fresh.wins_x.to_str()}-${fresh.wins_o.to_str()} O." }
    }

apply_token : Model, Str -> Model
apply_token = |model, cmd|
    match Str.split_on(cmd, " ") {
        [number, axis] => match U64.from_str(number) {
            Ok(n) if n >= 1 and n <= 19 => {
                cell = cell_at_index(model.cells, n - 1)
                move(model, cell.q, cell.r, axis)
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
        else if model.result == "draw" { "Draw" } else { "${model.result} wins!" }
    mode_label = if model.cpu { "Solo, CPU is O" } else { "Hotseat" }
    dist_x = dist_label(route_distance(model, "X"))
    dist_o = dist_label(route_distance(model, "O"))
    score_line = "Route needs: X ${dist_x}  •  O ${dist_o}  •  Series X ${live_wins(model, "X").to_str()}-${live_wins(model, "O").to_str()} O, draws ${live_draws(model).to_str()}"
    buttons = if model.cpu { "[Hotseat] [Hint] [Undo] [Next] [Reset]" } else { "[Solo] [Hint] [Undo] [Next] [Reset]" }
    Str.join_with([
        "Harbor Hex  •  ${status}  •  ${model.ply_count.to_str()}/19  •  ${mode_label}",
        "    ${draw_row(model, -2)}",
        "  ${draw_row(model, -1)}",
        draw_row(model, 0),
        "  ${draw_row(model, 1)}",
        "    ${draw_row(model, 2)}",
        score_line,
        message_line(model),
        buttons,
        "Move <cell 1-19> <axis>: 10 q    q ─   r ╲   s ╱",
        "Words: solo hotseat hint undo next rematch reset",
    ], "\n")
}

dist_label : U64 -> Str
dist_label = |dist| if dist >= 99 { "blocked" } else { dist.to_str() }

# The message line: DANGER when the opponent completes its route next move,
# otherwise the last note (hint, CPU move), otherwise how routes work.
message_line : Model -> Str
message_line = |model| {
    opp = other(model.turn)
    danger = model.result == "" and opp_can_win(model, opp)
    if model.result != "" {
        if model.note != "" {
            "${model.note} Next = rematch, Reset = fresh board."
        } else {
            "Game over. Next = rematch (series banked), Reset = fresh board."
        }
    } else if danger and model.note != "" {
        "DANGER: ${opp} wins next unless blocked!  ${model.note}"
    } else if danger {
        "DANGER: ${opp} wins next move unless blocked!"
    } else if model.note != "" {
        model.note
    } else {
        "X links west-east, O links north-south, one straight channel."
    }
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

# Records keep the original fields first; mode, live series tally, route
# needs (-1 when blocked), and danger are additive.
records : Model -> Str
records = |model| {
    mode_name = if model.cpu { "solo" } else { "hotseat" }
    cpu_json = if model.cpu { "true" } else { "false" }
    danger_json = if model.result == "" and opp_can_win(model, other(model.turn)) { "true" } else { "false" }
    "{\"app_id\":\"harbor-hex\",\"moves\":${model.ply_count.to_str()},\"turn\":\"${model.turn}\",\"result\":\"${model.result}\",\"mode\":\"${mode_name}\",\"cpu\":${cpu_json},\"wins_x\":${live_wins(model, "X").to_str()},\"wins_o\":${live_wins(model, "O").to_str()},\"draws\":${live_draws(model).to_str()},\"route_x\":${dist_json(route_distance(model, "X"))},\"route_o\":${dist_json(route_distance(model, "O"))},\"danger\":${danger_json}}"
}

dist_json : U64 -> Str
dist_json = |dist| if dist >= 99 { "-1" } else { dist.to_str() }

wants : Model -> Str
wants = |_model| "{}"

# Snapshot HH2 carries mode, banked series, and note ahead of the move list:
# HH2;<cpu 0|1>;<wins_x>;<wins_o>;<draws>;<note or ->;<move>;...
# Legacy HH1;<move>;... still restores as a hotseat game with no series.
# Both are verified by replaying the moves and comparing canonical output.
snapshot : Model -> Str
snapshot = |model| {
    cpu_digit = if model.cpu { "1" } else { "0" }
    note_field = if model.note == "" { "-" } else { model.note }
    header_line = "HH2;${cpu_digit};${model.wins_x.to_str()};${model.wins_o.to_str()};${model.draws.to_str()};${note_field}"
    Str.join_with(List.concat([header_line], model.moves), ";")
}

legacy_snapshot : Model -> Str
legacy_snapshot = |model| Str.join_with(List.concat(["HH1"], model.moves), ";")

restore : Str -> Model
restore = |raw|
    if List.len(Str.to_utf8(raw)) > 192 {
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
            if snapshot(restored) == raw { restored } else { initial }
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

## Matching channel ends never turn a corner: a connected component keeps one
## axis in a straight line, and only the r=0 row reaches both X docks while
## only the q=0 column reaches both O docks. Route distance is therefore
## exact: empty cells left on that line, or 99 when the line is blocked by
## an opponent cell or an own cell laid on the wrong axis.
line_indices : Str -> List(U64)
line_indices = |owner| if owner == "X" { [0, 4, 9, 14, 18] } else { [7, 8, 9, 10, 11] }

line_axis : Str -> Str
line_axis = |owner| if owner == "X" { "q" } else { "r" }

route_distance : Model, Str -> U64
route_distance = |model, owner| {
    start : { dist : U64, blocked : Bool }
    start = { dist: 0, blocked: Bool.False }
    acc = List.fold(line_indices(owner), start, |state, index| {
        cell = cell_at_index(model.cells, index)
        if cell.owner != "" and (cell.owner != owner or cell.axis != line_axis(owner)) {
            { ..state, blocked: Bool.True }
        } else if cell.owner == "" {
            { ..state, dist: state.dist + 1 }
        } else {
            state
        }
    })
    if acc.blocked { 99 } else { acc.dist }
}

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
    found: Bool.False,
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
    } else {
        Bool.False
    }

## The CPU plays O with the same greedy scoring as hint.
cpu_reply : Model -> Model
cpu_reply = |model|
    if !model.cpu or model.result != "" or model.turn != "O" {
        model
    } else {
        cand = best_move(model, "O")
        if !cand.found {
            model
        } else {
            placed = move(model, cand.q, cand.r, cand.axis)
            if placed.result == "O" {
                { ..placed, note: "CPU played ${cand.token} — CPU wins!" }
            } else if placed.result == "draw" {
                { ..placed, note: "CPU played ${cand.token} — draw." }
            } else {
                { ..placed, note: "CPU played ${cand.token}." }
            }
        }
    }

## Opposite edge pairs are the three channel orientations. Edge indices follow
## (+q, +s, -r, -q, -s, +r) around each hex.
axis_faces : Str, U64 -> Bool
axis_faces = |axis, edge|
    if axis == "q" { edge == 0 or edge == 3 }
    else if axis == "s" { edge == 1 or edge == 4 }
    else { edge == 2 or edge == 5 }

edge_steps : List({ dq : I64, dr : I64 })
edge_steps = [
    { dq: 1, dr: 0 },
    { dq: 1, dr: -1 },
    { dq: 0, dr: -1 },
    { dq: -1, dr: 0 },
    { dq: -1, dr: 1 },
    { dq: 0, dr: 1 },
]

## A dock is reached only through a channel end facing out of the matching shore.
at_dock : Cell, Str, U64 -> Bool
at_dock = |cell, owner, dock|
    if cell.owner != owner { Bool.False }
    else if owner == "X" and dock == 0 { cell.q == -2 and axis_faces(cell.axis, 3) }
    else if owner == "X" and dock == 1 { cell.q == 2 and axis_faces(cell.axis, 0) }
    else if owner == "O" and dock == 0 { cell.r == -2 and axis_faces(cell.axis, 2) }
    else if owner == "O" and dock == 1 { cell.r == 2 and axis_faces(cell.axis, 5) }
    else { Bool.False }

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
    else if owner == "X" and dock == 0 { cell.q == -2 and (cell.axis == "q") }
    else if owner == "X" and dock == 1 { cell.q == 2 and (cell.axis == "q") }
    else if owner == "O" and dock == 0 { cell.r == -2 and (cell.axis == "r") }
    else if owner == "O" and dock == 1 { cell.r == 2 and (cell.axis == "r") }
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
    (axis == "q" and (edge == 0 or edge == 3))
        or (axis == "s" and (edge == 1 or edge == 4))
        or (axis == "r" and (edge == 2 or edge == 5))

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

## Named oracle test: adjacent cells do not connect through a mismatched edge.
expect {
    model = place(row_q(initial, "X"), 0, 0, "X", "s")
    has_route(model, "X") == Bool.False and bfs_oracle(model, "X") == Bool.False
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
    won.result == "X" and won.ply_count == 9 and restore(snapshot(won)) == won and
        update(won, 1, "12 r") == won and update(won, 1, "reset") == initial and
        restore("HH1;1 q;1 q") == initial
}

## Solo is opt-in and the CPU (O) replies inside the same update, taking the
## center against a west-dock opening; toggling solo on O's turn moves at
## once, and hotseat/cpu off hand O back to a human with no auto-reply.
expect {
    after_x = update(update(initial, 1, "solo"), 1, "1 q")
    toggled = update(update(initial, 1, "1 q"), 1, "solo")
    back = update(after_x, 1, "hotseat")
    manual = update(back, 1, "2 q")
    after_x.cpu and after_x.ply_count == 2 and after_x.turn == "X"
        and cell_at_index(after_x.cells, 9).owner == "O"
        and Str.contains(after_x.note, "CPU played 10 r")
        and toggled.ply_count == 2 and cell_at_index(toggled.cells, 9).owner == "O"
        and !back.cpu and !(update(after_x, 1, "cpu off").cpu)
        and manual.ply_count == 3 and manual.turn == "O"
}

## A scripted solo game (X tries the west cells on q) reaches a result: the
## CPU takes the center and completes its column. Next then banks the CPU win
## and deals a fresh solo board.
expect {
    solo_start = update(initial, 1, "solo")
    scripted = List.fold(["1 q", "2 q", "3 q", "4 q", "5 q"], solo_start, |acc_model, token|
        update(acc_model, 1, token),
    )
    rematch = update(scripted, 1, "next")
    scripted.result == "O" and scripted.ply_count == 10 and scripted.turn == "X"
        and rematch.cpu and rematch.ply_count == 0 and rematch.result == ""
        and rematch.wins_o == 1 and rematch.moves == []
        and restore(snapshot(rematch)) == rematch
}

## Hint is free and names a legal best move: the center on q at the start,
## with board, turn, and move list untouched.
expect {
    hinted = update(initial, 1, "hint")
    hinted.ply_count == 0 and hinted.moves == [] and hinted.turn == "X"
        and hinted.cells == initial.cells
        and Str.contains(hinted.note, "10 q")
        and update(initial, 1, "10 q").ply_count == 1
}

## DANGER shows when O is one move from its route, and hint names the block.
expect {
    threatened = restore("HH1;1 q;8 r;2 q;9 r;3 q;11 r;19 q;12 r")
    hinted = update(threatened, 1, "hint")
    blocked = update(threatened, 1, "10 q")
    threatened.turn == "X" and Str.contains(view(threatened), "DANGER")
        and Str.contains(hinted.note, "10 q") and Str.contains(hinted.note, "blocks O")
        and route_distance(blocked, "O") == 99
}

## Undo takes back one ply in hotseat and both plies against the CPU, and
## reopens a finished game.
expect {
    two = update(update(initial, 1, "1 q"), 1, "8 r")
    one = update(two, 1, "undo")
    solo_after = update(update(initial, 1, "solo"), 1, "1 q")
    won = restore("HH1;1 q;2 s;5 q;3 s;10 q;4 s;15 q;6 s;19 q")
    unwon = update(won, 1, "undo")
    one.ply_count == 1 and one.turn == "O" and one.moves == ["1 q"]
        and update(one, 1, "undo") == initial
        and update(solo_after, 1, "undo") == { ..initial, cpu: Bool.True }
        and unwon.result == "" and unwon.ply_count == 8
}

## Next/rematch after a result banks the series and keeps the mode; next
## mid-game is refused, and reset keeps mode and banked series.
expect {
    won = restore("HH1;1 q;2 s;5 q;3 s;10 q;4 s;15 q;6 s;19 q")
    rematch = update(won, 1, "next")
    started = update(initial, 1, "10 q")
    refused = update(started, 1, "next")
    solo_game = update(update(initial, 1, "solo"), 1, "1 q")
    reset_solo = update(solo_game, 1, "reset")
    rematch.ply_count == 0 and rematch.result == "" and rematch.wins_x == 1 and !rematch.cpu
        and update(won, 1, "rematch") == rematch
        and update(rematch, 1, "reset").wins_x == 1
        and refused.ply_count == 1 and refused.moves == started.moves
        and Str.contains(refused.note, "Finish first")
        and reset_solo.cpu and reset_solo.ply_count == 0 and reset_solo.wins_o == 0
}

## Legacy HH1 snapshots still restore (hotseat, no series), and HH2 carries
## cpu, banked series, and note through a round trip; bad fields restart.
expect {
    legacy = restore("HH1;1 q;8 r")
    solo_after = update(update(initial, 1, "solo"), 1, "1 q")
    carried = restore("HH2;1;2;3;1;-")
    legacy.ply_count == 2 and legacy.turn == "X" and !legacy.cpu and legacy.wins_x == 0
        and Str.contains(snapshot(legacy), "HH2;0;0;0;0;-;1 q;8 r")
        and restore(snapshot(legacy)) == legacy
        and restore(snapshot(solo_after)) == solo_after
        and carried.cpu and carried.wins_x == 2 and carried.wins_o == 3 and carried.draws == 1
        and restore("HH2;9;0;0;0;-") == initial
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

## Declared buttons and word aliases drive the same actions, the view shows
## live route needs, and records carry the additive fields.
expect {
    Str.contains(view(initial), "[Solo]") and Str.contains(view(initial), "[Hint]")
        and Str.contains(view(initial), "[Undo]") and Str.contains(view(initial), "[Next]")
        and Str.contains(view(initial), "[Reset]")
        and Str.contains(view(update(initial, 1, "solo")), "[Hotseat]")
        and Str.contains(view(initial), "Route needs: X 5")
        and update(initial, 1, "[Solo]") == update(initial, 1, "solo")
        and update(initial, 1, "[Hint]") == update(initial, 1, "hint")
        and Str.contains(records(update(initial, 1, "solo")), "\"mode\":\"solo\"")
        and Str.contains(records(initial), "\"route_x\":5")
        and Str.contains(records(initial), "\"danger\":false")
}
