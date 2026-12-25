import lib.RocJson
import lib.Pointer
import lib.RocList
import lib.RocText

## Slitherlink: draw one closed loop along the edges of a square grid of
## cells. A numbered cell must have exactly that many of its four sides on
## the loop, and the loop never branches or crosses itself.
##
## The grid has (n+1) x (n+1) points. Horizontal edges `h <row> <col>` lie
## on point row 1..n+1 above cell column 1..n; vertical edges `v <row> <col>`
## lie beside cell row 1..n on point column 1..n+1. An edge is unknown (0),
## on the loop (1) or crossed out (2). The seed picks a puzzle from the bank
## and one of its eight rotations or reflections. At deal time a sound
## propagation solver must decide every edge from the clues alone, which
## proves the puzzle has exactly one solution; a puzzle that fails the check
## is skipped. The game is won when every clue is met and the loop edges
## form one closed cycle.
##
## Every move is a pure transition. An illegal move (out of range,
## malformed, an edge already in that state, or any move after the win)
## returns the state unchanged.

Puzzle : { name : Str, rows : List(Str) }

Model : {
    seed : U64,
    size_pref : U64,
    name : Str,
    transform : U64,
    size : U64,
    clues : List(U64),
    solution : List(U8),
    edges : List(U8),
    history : List(Str),
    unique : Bool,
    won : Bool,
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
    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = { init: init, update: |m, line| update(m, 0, line), view: view }
}

## ---- puzzle bank -----------------------------------------------------------

## Clue grids: a digit is a clue and `.` is a cell without one. Each puzzle
## was generated from a random simple loop and thinned while the solver
## below could still decide every edge.
bank : List(Puzzle)
bank = [
    { name: "5a", rows: [".112.", ".3..1", ".221.", "00.22", "..0.."] },
    { name: "5b", rows: ["21.1.", "..20.", ".1.0.", ".2...", ".20.0"] },
    { name: "5c", rows: [".2.12", ".1..1", "12101", "0.2..", "..011"] },
    { name: "7a", rows: ["2.11..0", "1.01..1", "10....0", "...2.1.", ".2.0.00", ".0.....", ".0..00."] },
    { name: "7b", rows: ["0.2.2..", ".21.0..", ".3..011", "02..0..", "...0...", ".20..0.", "123..0."] },
    { name: "7c", rows: [".0.0...", "0..1100", "....2..", "120...0", "...011.", ".0001..", ".2....0"] },
    {
        name: "10a",
        rows: [".0..00...0", "..1.11.1.1", "212..1.01.", "100..0..2.", "1.....0...", "...00.13.0", ".1.00013..", "30........", "...221.1.0", "0.....10.."],
    },
    {
        name: "10b",
        rows: [".1.111..0.", "02.0..2001", ".2.0......", "121..0....", "0...0..00.", ".0..0.0.0.", "....0.....", "0.1.2.22.3", "0.00110222", "0.......2."],
    },
]

## The clue value of a cell with no clue.
no_clue : U64
no_clue = 9

## ---- deal --------------------------------------------------------------------

init : U64 -> Model
init = |seed| deal(seed, 0)

## Deal from the puzzles of the requested size (0 = any size). The seed
## picks the starting puzzle and the transform; puzzles that fail the
## unique-solution check are skipped.
deal : U64, U64 -> Model
deal = |seed, pref| {
    pool = List.keep_if(bank, |p| pref == 0 or List.len(p.rows) == pref)
    count = List.len(pool)
    if count == 0 {
        deal(seed, 0)
    } else {
        start = seed % count
        transform = (seed / count) % 8
        first_try = build(seed, pref, transform, List.get(pool, start) ?? { name: "", rows: [] })
        try_from(pool, seed, pref, transform, start, 0, first_try)
    }
}

try_from : List(Puzzle), U64, U64, U64, U64, U64, Model -> Model
try_from = |pool, seed, pref, transform, start, offset, fallback| {
    count = List.len(pool)
    if offset >= count {
        fallback
    } else {
        puzzle = List.get(pool, (start + offset) % count) ?? { name: "", rows: [] }
        model = build(seed, pref, transform, puzzle)
        if model.unique { model } else { try_from(pool, seed, pref, transform, start, offset + 1, fallback) }
    }
}

build : U64, U64, U64, Puzzle -> Model
build = |seed, pref, transform, puzzle| {
    n = List.len(puzzle.rows)
    clues = clue_grid(puzzle.rows, n, transform)
    solved = solve(n, clues, List.repeat(0, edge_count(n)), edge_count(n) + 1)
    solution = match solved { Ok(edges) => edges Err(_) => [] }
    {
        seed,
        size_pref: pref,
        name: puzzle.name,
        transform,
        size: n,
        clues,
        solution,
        edges: List.repeat(0, edge_count(n)),
        history: [],
        unique: n > 0 and !(List.is_empty(solution)) and is_loop(n, solution),
        won: Bool.False,
    }
}

## One of the eight rotations and reflections of a square clue grid.
clue_grid : List(Str), U64, U64 -> List(U64)
clue_grid = |rows, n, t| {
    bytes = List.map(rows, Str.to_utf8)
    List.map(RocList.range(0, n * n), |i| {
        r = i / n
        c = i % n
        last = n - 1
        src =
            if t == 1 {
                { r: c, c: last - r }
            } else if t == 2 {
                { r: last - r, c: last - c }
            } else if t == 3 {
                { r: last - c, c: r }
            } else if t == 4 {
                { r, c: last - c }
            } else if t == 5 {
                { r: last - r, c }
            } else if t == 6 {
                { r: c, c: r }
            } else if t == 7 {
                { r: last - c, c: last - r }
            } else {
                { r, c }
            }
        byte = List.get(List.get(bytes, src.r) ?? [], src.c) ?? 46
        if byte == 48 {
            0
        } else if byte == 49 {
            1
        } else if byte == 50 {
            2
        } else if byte == 51 {
            3
        } else if byte == 52 {
            4
        } else {
            no_clue
        }
    })
}

## ---- geometry ----------------------------------------------------------------

## Horizontal edges come first, row by row; vertical edges follow.
edge_count : U64 -> U64
edge_count = |n| 2 * n * (n + 1)

h_edge : U64, U64, U64 -> U64
h_edge = |n, r, c| r * n + c

v_edge : U64, U64, U64 -> U64
v_edge = |n, r, c| n * (n + 1) + r * (n + 1) + c

cell_edges : U64, U64 -> List(U64)
cell_edges = |n, i| {
    r = i / n
    c = i % n
    [h_edge(n, r, c), h_edge(n, r + 1, c), v_edge(n, r, c), v_edge(n, r, c + 1)]
}

vertex_edges : U64, U64 -> List(U64)
vertex_edges = |n, p| {
    r = p / (n + 1)
    c = p % (n + 1)
    left = if c > 0 { [h_edge(n, r, c - 1)] } else { [] }
    right = if c < n { [h_edge(n, r, c)] } else { [] }
    up = if r > 0 { [v_edge(n, r - 1, c)] } else { [] }
    down = if r < n { [v_edge(n, r, c)] } else { [] }
    List.concat(List.concat(left, right), List.concat(up, down))
}

## The two points an edge joins.
edge_ends : U64, U64 -> { a : U64, b : U64 }
edge_ends = |n, e| {
    hcount = n * (n + 1)
    if e < hcount {
        r = e / n
        c = e % n
        { a: r * (n + 1) + c, b: r * (n + 1) + c + 1 }
    } else {
        k = e - hcount
        r = k / (n + 1)
        c = k % (n + 1)
        { a: r * (n + 1) + c, b: (r + 1) * (n + 1) + c }
    }
}

state_of : List(U8), U64 -> U8
state_of = |edges, e| List.get(edges, e) ?? 0

count_lines : List(U8), List(U64) -> U64
count_lines = |edges, es| List.len(List.keep_if(es, |e| state_of(edges, e) == 1))

degrees : U64, List(U8) -> List(U64)
degrees = |n, edges| List.map(RocList.range(0, (n + 1) * (n + 1)), |p| count_lines(edges, vertex_edges(n, p)))

## Follow loop edges from `at` until the path ends or returns to `start`.
## The step guard stops the walk on a malformed graph.
walk : U64, List(U8), U64, U64, U64, U64 -> { end : U64, length : U64 }
walk = |n, edges, start, at, prev, length| {
    if length > edge_count(n) {
        trip_of(at, length)
    } else {
        match List.find_first(vertex_edges(n, at), |e| e != prev and state_of(edges, e) == 1) {
            Ok(e) => {
                ends = edge_ends(n, e)
                other = if ends.a == at { ends.b } else { ends.a }
                if other == start { trip_of(other, length + 1) } else { walk(n, edges, start, other, e, length + 1) }
            }
            Err(_) => trip_of(at, length)
        }
    }
}

trip_of : U64, U64 -> { end : U64, length : U64 }
trip_of = |end, length| { end, length }

## True when the loop edges form exactly one closed cycle.
is_loop : U64, List(U8) -> Bool
is_loop = |n, edges| {
    total = List.len(List.keep_if(edges, |v| v == 1))
    if total == 0 or !(List.all(degrees(n, edges), |d| d == 0 or d == 2)) {
        Bool.False
    } else {
        match List.find_first(RocList.range(0, edge_count(n)), |e| state_of(edges, e) == 1) {
            Ok(first) => {
                start = edge_ends(n, first).a
                trip = walk(n, edges, start, start, edge_count(n), 0)
                trip.end == start and trip.length == total
            }
            Err(_) => Bool.False
        }
    }
}

clues_met : U64, List(U64), List(U8) -> Bool
clues_met = |n, clues, edges| List.all(RocList.range(0, n * n), |i| {
    k = List.get(clues, i) ?? no_clue
    k == no_clue or count_lines(edges, cell_edges(n, i)) == k
})

## ---- solver --------------------------------------------------------------------

## Repeat sound deductions until nothing changes. Every rule only sets an
## edge that all solutions share, so a fully decided result is the unique
## solution. `Stuck` means the rules could not decide every edge.
solve : U64, List(U64), List(U8), U64 -> Try(List(U8), [Contradiction, Stuck])
solve = |n, clues, edges, budget| {
    if budget == 0 {
        Err(Stuck)
    } else {
        match deduce(n, clues, edges) {
            Ok(next) => {
                if next != edges {
                    solve(n, clues, next, budget - 1)
                } else if List.contains(edges, 0) {
                    Err(Stuck)
                } else {
                    Ok(edges)
                }
            }
            Err(_) => Err(Contradiction)
        }
    }
}

deduce : U64, List(U64), List(U8) -> Try(List(U8), [Contradiction])
deduce = |n, clues, edges| {
    after_cells = List.fold(RocList.range(0, n * n), Ok(edges), |acc, i| match acc {
        Ok(cur) => {
            k = List.get(clues, i) ?? no_clue
            if k == no_clue { Ok(cur) } else { cell_rule(cur, cell_edges(n, i), k) }
        }
        Err(e) => Err(e)
    })
    after_points = List.fold(RocList.range(0, (n + 1) * (n + 1)), after_cells, |acc, p| match acc {
        Ok(cur) => point_rule(cur, vertex_edges(n, p))
        Err(e) => Err(e)
    })
    match after_points {
        Ok(cur) => Ok(loop_rule(n, cur))
        Err(e) => Err(e)
    }
}

## A clue k: with k loop sides the rest are crossed; with only k sides
## still possible they are all loop sides.
cell_rule : List(U8), List(U64), U64 -> Try(List(U8), [Contradiction])
cell_rule = |cur, es, k| {
    lines = count_lines(cur, es)
    open = List.keep_if(es, |e| state_of(cur, e) == 0)
    u = List.len(open)
    if lines > k or lines + u < k {
        Err(Contradiction)
    } else if u > 0 and lines == k {
        Ok(set_all(cur, open, 2))
    } else if u > 0 and lines + u == k {
        Ok(set_all(cur, open, 1))
    } else {
        Ok(cur)
    }
}

## A point has loop degree 0 or 2.
point_rule : List(U8), List(U64) -> Try(List(U8), [Contradiction])
point_rule = |cur, es| {
    lines = count_lines(cur, es)
    open = List.keep_if(es, |e| state_of(cur, e) == 0)
    u = List.len(open)
    if lines > 2 or (lines == 1 and u == 0) {
        Err(Contradiction)
    } else if u > 0 and lines == 2 {
        Ok(set_all(cur, open, 2))
    } else if lines == 1 and u == 1 {
        Ok(set_all(cur, open, 1))
    } else if lines == 0 and u == 1 {
        Ok(set_all(cur, open, 2))
    } else {
        Ok(cur)
    }
}

## An open edge that joins the two ends of one path would close a loop. When
## other loop edges lie outside that path the closed loop could not be the
## only one, so the edge is crossed.
loop_rule : U64, List(U8) -> List(U8)
loop_rule = |n, cur| {
    deg = degrees(n, cur)
    total = List.len(List.keep_if(cur, |v| v == 1))
    List.fold(RocList.range(0, edge_count(n)), cur, |acc, e| {
        ends = edge_ends(n, e)
        candidate = state_of(cur, e) == 0 and (List.get(deg, ends.a) ?? 0) == 1 and (List.get(deg, ends.b) ?? 0) == 1
        if candidate {
            trip = walk(n, cur, ends.a, ends.a, edge_count(n), 0)
            if trip.end == ends.b and trip.length < total { set_at(acc, e, 2) } else { acc }
        } else {
            acc
        }
    })
}

set_all : List(U8), List(U64), U8 -> List(U8)
set_all = |list, spots, v| List.fold(spots, list, |acc, i| set_at(acc, i, v))

## ---- moves -------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = RocText.lowercase(List.get(args, 0) ?? "")
    if command == "undo" and List.len(args) == 1 {
        if List.is_empty(model.history) {
            model
        } else {
            List.fold(List.drop_last(model.history, 1), deal(model.seed, model.size_pref), |m, move| apply_move(m, move))
        }
    } else if command == "hint" and List.len(args) == 1 {
        hint_move(model)
    } else if command == "next" and List.len(args) == 1 {
        if model.won { deal(model.seed + 1, model.size_pref) } else { model }
    } else if command == "reset" and List.len(args) == 1 {
        if List.is_empty(model.history) { model } else { deal(model.seed, model.size_pref) }
    } else if command == "new" and (List.len(args) == 2 or List.len(args) == 3) {
        new_game(model, List.get(args, 1) ?? "", List.get(args, 2) ?? "0")
    } else if command == "" {
        model
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else {
        apply_move(model, Str.join_with(List.map(args, RocText.lowercase), " "))
    }
}

## Clues currently satisfied exactly, the live-progress count.
clues_satisfied : Model -> U64
clues_satisfied = |model| List.len(List.keep_if(RocList.range(0, model.size * model.size), |i| {
    clue = List.get(model.clues, i) ?? no_clue
    clue != no_clue and count_lines(model.edges, cell_edges(model.size, i)) == clue
}))

clue_total : Model -> U64
clue_total = |model| List.len(List.keep_if(model.clues, |k| k != no_clue))

## Live arcade score: 50 per satisfied clue, 500 for the solved loop.
score : Model -> U64
score = |model| clues_satisfied(model) * 50 + (if model.won { 500 } else { 0 })

## Hint: fix the first edge that disagrees with the unique solution -
## draw a missing loop edge, or clear a wrongly drawn one. Recorded as
## the canonical move, so snapshots replay it like any other move.
hint_move : Model -> Model
hint_move = |model| {
    if model.won {
        model
    } else {
        wrong = List.find_first(RocList.range(0, edge_count(model.size)), |e| {
            want = state_of(model.solution, e)
            have = state_of(model.edges, e)
            (want == 1 and have != 1) or (want != 1 and have == 1)
        })
        match wrong {
            Ok(e) => apply_move(model, "${if state_of(model.solution, e) == 1 { "line" } else { "clear" }} ${edge_name(model.size, e)}")
            Err(_) => model
        }
    }
}

new_game : Model, Str, Str -> Model
new_game = |model, seed_text, size_text| match U64.from_str(seed_text) {
    Ok(seed) => match U64.from_str(size_text) {
        Ok(pref) => if pref == 0 or pref == 5 or pref == 7 or pref == 10 { deal(seed, pref) } else { model }
        Err(_) => model
    }
    Err(_) => model
}

## Apply one canonical move and record it, or return the model unchanged.
apply_move : Model, Str -> Model
apply_move = |model, move| {
    if model.won {
        model
    } else {
        match next_edges(model, move) {
            Ok(edges) => {
                if edges == model.edges {
                    model
                } else {
                    won = clues_met(model.size, model.clues, edges) and is_loop(model.size, edges)
                    { ..model, edges, history: List.append(model.history, move), won }
                }
            }
            Err(_) => model
        }
    }
}

next_edges : Model, Str -> Try(List(U8), [Illegal])
next_edges = |model, move| {
    args = Str.split_on(move, " ")
    command = List.get(args, 0) ?? ""
    if List.len(args) == 4 and (command == "line" or command == "cross" or command == "clear") {
        e = parse_edge(model.size, List.get(args, 1) ?? "", List.get(args, 2) ?? "", List.get(args, 3) ?? "")
        if e >= edge_count(model.size) {
            Err(Illegal)
        } else {
            value = if command == "line" { 1 } else if command == "cross" { 2 } else { 0 }
            Ok(set_at(model.edges, e, value))
        }
    } else {
        Err(Illegal)
    }
}

## An edge from its kind and 1-based row and column, or `edge_count` when
## the name is out of range or malformed.
parse_edge : U64, Str, Str, Str -> U64
parse_edge = |n, kind, row_text, col_text| match U64.from_str(row_text) {
    Ok(r) => match U64.from_str(col_text) {
        Ok(c) => {
            if kind == "h" and r >= 1 and r <= n + 1 and c >= 1 and c <= n {
                h_edge(n, r - 1, c - 1)
            } else if kind == "v" and r >= 1 and r <= n and c >= 1 and c <= n + 1 {
                v_edge(n, r - 1, c - 1)
            } else {
                edge_count(n)
            }
        }
        Err(_) => edge_count(n)
    }
    Err(_) => edge_count(n)
}

## The canonical name of an edge, as `parse_edge` reads it.
edge_name : U64, U64 -> Str
edge_name = |n, e| {
    hcount = n * (n + 1)
    if e < hcount {
        "h ${(e / n + 1).to_str()} ${(e % n + 1).to_str()}"
    } else {
        k = e - hcount
        "v ${(k / (n + 1) + 1).to_str()} ${(k % (n + 1) + 1).to_str()}"
    }
}

## Pointer coordinates are on the drawing lattice, 0..2n each way: points
## sit at even x and even y, a horizontal edge at odd x and even y, and a
## vertical edge at even x and odd y. A primary click cycles an edge from
## unknown to loop to crossed; a secondary click toggles the cross.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        tap = Pointer.read(event)
        button = tap.button
        valid = tap.release and tap.is_click and (button == "primary" or button == "secondary")
        x = tap.x
        y = tap.y
        n = model.size
        e =
            if x > 2 * n or y > 2 * n {
                edge_count(n)
            } else if y % 2 == 0 and x % 2 == 1 {
                h_edge(n, y / 2, x / 2)
            } else if y % 2 == 1 and x % 2 == 0 {
                v_edge(n, y / 2, x / 2)
            } else {
                edge_count(n)
            }
        if !valid or e >= edge_count(n) {
            model
        } else {
            current = state_of(model.edges, e)
            command =
                if button == "primary" {
                    if current == 0 { "line" } else if current == 1 { "cross" } else { "clear" }
                } else if current == 2 {
                    "clear"
                } else {
                    "cross"
                }
            apply_move(model, "${command} ${edge_name(n, e)}")
        }
    }
    Err(_) => model
}

## ---- views -------------------------------------------------------------------

h_text : U8 -> Str
h_text = |v| if v == 1 { "---" } else if v == 2 { " x " } else { "   " }

v_text : U8 -> Str
v_text = |v| if v == 1 { "|" } else if v == 2 { "x" } else { " " }

clue_char : U64 -> Str
clue_char = |k| if k == no_clue { " " } else { k.to_str() }

view : Model -> Str
view = |model| {
    n = model.size
    numbers = "   ${Str.join_with(List.map(RocList.range(0, n), |c| "${RocText.pad_left((c + 1).to_str(), 3)} "), "")}"
    point_line = |r| {
        spans = Str.join_with(List.map(RocList.range(0, n), |c| "+${h_text(state_of(model.edges, h_edge(n, r, c)))}"), "")
        "${RocText.pad_left((r + 1).to_str(), 2)} ${spans}+"
    }
    cell_line = |r| {
        spans = Str.join_with(
            List.map(RocList.range(0, n), |c| {
                clue = List.get(model.clues, r * n + c) ?? no_clue
                "${v_text(state_of(model.edges, v_edge(n, r, c)))} ${clue_char(clue)} "
            }),
            "",
        )
        "   ${spans}${v_text(state_of(model.edges, v_edge(n, r, n)))}"
    }
    grid_lines = List.fold(RocList.range(0, n), [], |acc, r| List.concat(acc, [point_line(r), cell_line(r)]))
    loop_edges = List.len(List.keep_if(model.edges, |v| v == 1))
    title = "SLITHERLINK ${n.to_str()}x${n.to_str()} seed=${model.seed.to_str()}"
    status = if model.won { "SOLVED: one loop, every clue met - score ${score(model).to_str()} - type next" } else { "Score ${score(model).to_str()} - clues ${clues_satisfied(model).to_str()}/${clue_total(model).to_str()} - loop edges ${loop_edges.to_str()} - moves ${List.len(model.history).to_str()}" }
    help = "[Undo] [Hint] [Next] [Reset] - line|cross|clear h <row> <col> or v <row> <col>, undo, hint, next, reset, new <seed> [5|7|10]"
    Str.join_with(List.concat(List.concat([title, numbers], grid_lines), [point_line(n), status, help]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## The public projection: the clues and the player's own edges. The
## solution never appears.
records : Model -> Str
records = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("slitherlink") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "size", value: RocJson.Number(model.size.to_str()) },
        { key: "clues", value: RocJson.from_strings(clue_rows(model.clues, model.size)) },
        { key: "h_edges", value: RocJson.from_strings(h_rows(model.edges, model.size)) },
        { key: "v_edges", value: RocJson.from_strings(v_rows(model.edges, model.size)) },
        { key: "moves", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "clues_met", value: RocJson.Number(clues_satisfied(model).to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("slitherlink") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "outcome", value: RocJson.String(if model.won { "won" } else { "in_progress" }) },
                { key: "summary", value: RocJson.String("${model.size.to_str()}x${model.size.to_str()} in ${List.len(model.history).to_str()} moves") },
            ]),
        },
    ]),
    "{}",
)

edge_char : U8 -> Str
edge_char = |v| if v == 1 { "#" } else if v == 2 { "x" } else { "." }

clue_rows : List(U64), U64 -> List(Str)
clue_rows = |clues, n| List.map(RocList.range(0, n), |r| Str.join_with(List.map(List.sublist(clues, { start: r * n, len: n }), |k| if k == no_clue { "." } else { k.to_str() }), ""))

## Horizontal edges as n+1 rows of n characters: `#` loop, `x` crossed, `.` unknown.
h_rows : List(U8), U64 -> List(Str)
h_rows = |edges, n| List.map(RocList.range(0, n + 1), |r| Str.join_with(List.map(RocList.range(0, n), |c| edge_char(state_of(edges, h_edge(n, r, c)))), ""))

## Vertical edges as n rows of n+1 characters.
v_rows : List(U8), U64 -> List(Str)
v_rows = |edges, n| List.map(RocList.range(0, n), |r| Str.join_with(List.map(RocList.range(0, n + 1), |c| edge_char(state_of(edges, v_edge(n, r, c)))), ""))

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: the seed and size choice fix the deal, and the
## history replays the moves. The edges are kept as a check on the replay.
snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "size_pref", value: RocJson.Number(model.size_pref.to_str()) },
        { key: "history", value: RocJson.from_strings(model.history) },
        { key: "h_edges", value: RocJson.from_strings(h_rows(model.edges, model.size)) },
        { key: "v_edges", value: RocJson.from_strings(v_rows(model.edges, model.size)) },
        { key: "won", value: RocJson.Bool(model.won) },
    ]),
    "{}",
)

## Re-deal and replay; any move that does not apply, or an edges or won
## field that disagrees with the replay, restores a fresh seed-zero game.
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        pref = RocJson.get_number_u64_or(doc, "size_pref", 0)
        well_formed = RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed") and RocJson.has_number_u64(doc, "size_pref") and (pref == 0 or pref == 5 or pref == 7 or pref == 10)
        if !well_formed {
            init(0)
        } else {
            base = deal(RocJson.get_number_u64_or(doc, "seed", 0), pref)
            replayed = List.fold(RocJson.get_strings_or(doc, "history", []), { model: base, ok: Bool.True }, |acc, move| {
                next = apply_move(acc.model, move)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            m = replayed.model
            consistent = replayed.ok and RocJson.get_strings_or(doc, "h_edges", []) == h_rows(m.edges, m.size) and RocJson.get_strings_or(doc, "v_edges", []) == v_rows(m.edges, m.size) and RocJson.get_bool_or(doc, "won", Bool.False) == m.won
            if consistent { m } else { init(0) }
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

set_at : List(U8), U64, U8 -> List(U8)
set_at = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

## ---- deterministic test oracle -------------------------------------------------

## One `line` move per loop edge of the solution, in edge order.
solving_moves : Model -> List(Str)
solving_moves = |model| {
    spots = List.keep_if(RocList.range(0, edge_count(model.size)), |e| state_of(model.solution, e) == 1)
    List.map(spots, |e| "line ${edge_name(model.size, e)}")
}

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

## Every puzzle in the bank, under every transform, passes the check.
expect List.all(bank, |p| List.all(RocList.range(0, 8), |t| build(0, 0, t, p).unique))

## A puzzle with too few clues is not unique, and contradictory clues fail.
expect !(build(0, 0, 0, { name: "bare", rows: [".....", ".....", ".....", ".....", "....3"] }).unique)
expect !(build(0, 0, 0, { name: "bad", rows: ["44...", ".....", ".....", ".....", "....."] }).unique)

## Geometry.
expect edge_count(5) == 60 and h_edge(5, 5, 4) == 29 and v_edge(5, 0, 0) == 30 and v_edge(5, 4, 5) == 59
expect cell_edges(5, 0) == [0, 5, 30, 31]
expect vertex_edges(5, 0) == [0, 30] and List.len(vertex_edges(5, 7)) == 4
expect edge_ends(5, 0) == { a: 0, b: 1 } and edge_ends(5, 30) == { a: 0, b: 6 }
expect edge_name(5, 0) == "h 1 1" and edge_name(5, 59) == "v 5 6" and parse_edge(5, "v", "5", "6") == 59 and parse_edge(5, "h", "7", "1") == 60

## A unit square is one loop; two separate squares are not.
expect is_loop(1, [1, 1, 1, 1])
expect is_loop(2, set_all(List.repeat(2, 12), [0, 1, 4, 5, 6, 9, 8, 11], 1))
expect !(is_loop(3, set_all(List.repeat(2, 24), [0, 3, 12, 13, 8, 11, 22, 23], 1)))
expect !(is_loop(2, set_all(List.repeat(2, 12), [0, 2, 6, 7, 1], 1)))
expect !(is_loop(2, List.repeat(2, 12)))

## The solver rules.
expect cell_rule([1, 0, 0, 0], [0, 1, 2, 3], 1) == Ok([1, 2, 2, 2])
expect cell_rule([2, 0, 0, 0], [0, 1, 2, 3], 3) == Ok([2, 1, 1, 1])
expect cell_rule([1, 1, 0, 0], [0, 1, 2, 3], 1) == Err(Contradiction)
expect point_rule([1, 0], [0, 1]) == Ok([1, 1])
expect point_rule([0, 0, 2], [0, 1, 2]) == Ok([0, 0, 2])
expect point_rule([1, 1, 1], [0, 1, 2]) == Err(Contradiction)

## Deal determinism: same seed, same deal; size choice honored.
expect deal(11, 0) == deal(11, 0)
expect init(3) == deal(3, 0)
expect deal(4, 5).size == 5 and deal(4, 7).size == 7 and deal(4, 10).size == 10
expect List.len(List.keep_if(RocList.range(0, 8), |t| deal(t * 3, 5).transform == t)) == 8
expect List.all(RocList.range(0, 16), |s| deal(s, 0).unique)
expect deal(9, 0).edges == List.repeat(0, edge_count(deal(9, 0).size))

## Illegal moves leave the state unchanged.
expect {
    g = deal(1, 5)
    List.all(["line h 0 1", "line h 7 1", "line h 1 6", "line v 6 1", "line v 1 7", "line d 1 1", "line h 1", "cross a b c", "clear h 1 1", "dance", "new x", "new 1 6", "reset", "{\"type\":\"pointer\"}"], |bad| update(g, 0, bad) == g)
}
expect {
    g = update(deal(1, 5), 0, "line h 2 3")
    update(g, 0, "line h 2 3") == g and update(g, 0, "LINE H 2 3") == g
}

## Moves and pointer cycling.
expect update(deal(1, 5), 0, "line h 2 3").edges == set_at(List.repeat(0, 60), 7, 1)
expect update(deal(1, 5), 0, "Cross V 1 1").history == ["cross v 1 1"]
expect {
    g = deal(1, 5)
    a = update(g, 0, Pointer.click("primary", 5, 2))
    b = update(a, 0, Pointer.click("primary", 5, 2))
    c = update(b, 0, Pointer.click("primary", 5, 2))
    d = update(c, 0, Pointer.click("secondary", 0, 1))
    e = update(d, 0, Pointer.click("secondary", 0, 1))
    a.history == ["line h 2 3"] and (state_of(b.edges, 7)) == 2 and c.edges == g.edges and d.history == ["line h 2 3", "cross h 2 3", "clear h 2 3", "cross v 1 1"] and e.edges == g.edges
}
expect update(deal(1, 5), 0, Pointer.click("primary", 0, 0)) == deal(1, 5)
expect update(deal(1, 5), 0, Pointer.click("primary", 1, 1)) == deal(1, 5)
expect update(deal(1, 5), 0, Pointer.click("middle", 1, 0)) == deal(1, 5)
expect update(deal(1, 5), 0, Pointer.click("primary", 11, 0)) == deal(1, 5)

## Win detection, for every size, and no moves after the win.
expect List.all([5, 7, 10], |size| {
    g = deal(8, size)
    done = play(g, solving_moves(g))
    done.won and done.edges != g.solution and !(play(g, List.drop_last(solving_moves(g), 1)).won) and update(done, 0, "clear h 1 1") == done
})

## Crosses do not matter for the win, and a wrong extra edge blocks it.
expect {
    g = deal(2, 7)
    crossed = play(g, List.map(List.keep_if(RocList.range(0, edge_count(7)), |e| state_of(g.solution, e) == 2), |e| "cross ${edge_name(7, e)}"))
    extra = List.find_first(RocList.range(0, edge_count(7)), |e| state_of(g.solution, e) == 2) ?? 0
    play(crossed, solving_moves(g)).won and !(play(update(g, 0, "line ${edge_name(7, extra)}"), solving_moves(g)).won)
}

## Snapshot and restore round-trip at every step, and a restored game
## finishes the same way.
expect {
    g = deal(13, 7)
    moves = List.concat(["line h 1 1", "cross v 2 2", "clear h 1 1"], solving_moves(g))
    steps = List.fold(moves, [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    List.all(steps, |s| restore(snapshot(s)) == s)
}
expect {
    g = deal(21, 10)
    half = play(g, List.take_first(solving_moves(g), 9))
    rest = List.drop_first(solving_moves(g), 9)
    play(restore(snapshot(half)), rest) == play(half, rest) and play(half, rest).won
}
expect restore("not json") == init(0)
expect {
    g = update(deal(2, 5), 0, "line h 1 1")
    tampered = Str.join_with(Str.split_on(snapshot(g), "\"won\":false"), "\"won\":true")
    restore(tampered) == init(0)
}
expect restore("{\"version\":1,\"seed\":2,\"size_pref\":5,\"history\":[\"line h 1 1\",\"line h 1 1\"],\"h_edges\":[],\"v_edges\":[],\"won\":false}") == init(0)
expect update(update(deal(2, 5), 0, "line h 1 1"), 0, "reset") == deal(2, 5)
expect update(deal(2, 5), 0, "new 7 10") == deal(7, 10)

## Hidden information: the records show the player's own edges and never
## the solution.
expect {
    g = deal(8, 7)
    steps = List.fold(List.drop_last(solving_moves(g), 1), [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    List.all(steps, |s| !(Str.contains(records(s), "solution")) and Str.contains(records(s), RocJson.encode_or(RocJson.from_strings(h_rows(s.edges, 7)), "{}")) and Str.contains(records(s), "\"won\":false"))
}
expect Str.contains(records(play(deal(8, 7), solving_moves(deal(8, 7)))), "\"outcome\":\"won\"")
expect Str.contains(view(play(deal(8, 7), solving_moves(deal(8, 7)))), "SOLVED: one loop")
expect Str.contains(view(deal(0, 5)), "SLITHERLINK 5x5 seed=0")

## Arcade flow: hint fixes a wrong/missing edge, undo replays one move
## shorter (even after the win), next deals only once solved.
expect {
    g = deal(8, 7)
    hinted = update(g, 0, "hint")
    List.len(hinted.history) == 1 and update(hinted, 0, "undo") == g and update(g, 0, "next") == g and Str.contains(view(g), "[Hint]")
}
expect {
    g = deal(8, 7)
    done = play(g, solving_moves(g))
    done.won and score(done) == clue_total(done) * 50 + 500 and update(done, 0, "next").seed == 9 and !(update(done, 0, "undo").won)
}
expect {
    g = deal(8, 7)
    wrong = update(g, 0, "line ${edge_name(7, List.get(List.keep_if(RocList.range(0, edge_count(7)), |e| state_of(g.solution, e) != 1), 0) ?? 0)}")
    fixed = update(wrong, 0, "hint")
    fixed.edges == g.edges and restore(snapshot(fixed)) == fixed
}
