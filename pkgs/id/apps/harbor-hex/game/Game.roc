# Harbor Hex is a pure connection-game model on a radius-two axial hex board.
# X joins the west/east q shores; O joins the north/south r shores.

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
}

init : U64 -> Model
init = |_seed| initial

update : Model, U64, Str -> Model
update = |model, _player, event| {
    cmd = Str.trim(event)
    if cmd == "reset" { initial } else { apply_token(model, cmd) }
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
    Str.join_with([
        "Harbor Hex  •  ${status}  •  ${model.ply_count.to_str()}/19",
        "    ${draw_row(model, -2)}",
        "  ${draw_row(model, -1)}",
        draw_row(model, 0),
        "  ${draw_row(model, 1)}",
        "    ${draw_row(model, 2)}",
        "X links west–east. O links north–south.",
        "Enter cell and axis, e.g. 10 q",
        "q ─   r ╲   s ╱    reset starts over",
    ], "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |model| "{\"app_id\":\"harbor-hex\",\"moves\":${model.ply_count.to_str()},\"turn\":\"${model.turn}\",\"result\":\"${model.result}\"}"

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| Str.join_with(List.concat(["HH1"], model.moves), ";")

restore : Str -> Model
restore = |raw|
    if List.len(Str.to_utf8(raw)) > 98 { initial }
    else {
        steps = List.drop_first(Str.split_on(raw, ";"), 1)
        restored = List.fold(steps, initial, apply_token)
        if snapshot(restored) == raw { restored } else { initial }
    }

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
