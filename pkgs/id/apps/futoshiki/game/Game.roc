import lib.RocJson

## Futoshiki: fill the 5x5 grid so every row and column holds the digits
## 1 to 5 once each, and every inequality sign between two neighbouring
## cells holds.
##
## Cells are row-major indices 0 to 24; text commands use 1-based rows and
## columns. Horizontal signs sit between a cell and the one to its right
## (`<` or `>`); vertical signs sit between a cell and the one below it
## (`^` when the upper cell is smaller, `v` when it is larger).
##
## The seed fixes the deal: a full Latin square is made by relabelling the
## digits and shuffling the rows and columns of a cyclic square. The deal
## starts with every cell given and every sign shown, then removes givens
## and signs in a seeded order; one stays removed only while a solution
## counter still finds exactly one solution. Easy keeps 28 givens and signs,
## medium 22 and hard as few as 16.
##
## The player places digits and keeps pencil candidates. A placement that
## repeats a digit in its row or column, or breaks a sign with a filled
## neighbour, counts as a mistake and stays highlighted until it is
## changed. The game is won when every cell is filled and nothing clashes;
## with one solution, that grid is the solution. The solution never appears
## in the view or the records before the win.
##
## Every move is a pure transition. An illegal move (a given cell, out of
## range, malformed, no change, or any move after the win) returns the
## state unchanged.

Model : {
    seed : U64,
    level : U64,
    solution : List(U64),
    givens : List(U64),
    hs : List(U64),
    vs : List(U64),
    cells : List(U64),
    notes : List(U64),
    selected : U64,
    mistakes : U64,
    history : List(Str),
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

## The clues of a deal: given digits (0 for blank) and the signs. A sign
## is 0 for none, 1 when the first cell of its pair is smaller and 2 when
## it is larger. hs[r * 4 + c] joins cells (r, c) and (r, c + 1); vs[r * 5 + c]
## joins cells (r, c) and (r + 1, c).
Puzzle : { givens : List(U64), hs : List(U64), vs : List(U64) }

Pair : { a : U64, b : U64 }

## One sign as seen from a cell: the other cell and whether this cell
## must be the smaller one.
Link : { other : U64, less : Bool }

## 25 is "no cell": the selection before the first pick.
no_cell : U64
no_cell = 25

## ---- seeded randomness ---------------------------------------------------------

## Xorshift64; a zero state is replaced so the sequence never sticks at 0.
rng_next : U64 -> U64
rng_next = |state| {
    s = if state == 0 { 88172645463325252 } else { state }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

## Fisher-Yates shuffle driven by the generator.
shuffle : List(U64), U64 -> { items : List(U64), state : U64 }
shuffle = |items, state| {
    n = List.len(items)
    List.fold(range(0, n), { items, state }, |acc, k| {
        i = n - 1 - k
        if i == 0 {
            acc
        } else {
            s = rng_next(acc.state)
            j = s % (i + 1)
            { items: swap(acc.items, i, j), state: s }
        }
    })
}

swap : List(U64), U64, U64 -> List(U64)
swap = |list, i, j| {
    a = List.get(list, i) ?? 0
    b = List.get(list, j) ?? 0
    set_at(set_at(list, i, b), j, a)
}

## ---- deal ------------------------------------------------------------------------

level_name : U64 -> Str
level_name = |level| if level == 1 { "easy" } else if level == 2 { "medium" } else { "hard" }

level_of : Str -> U64
level_of = |text| if text == "easy" { 1 } else if text == "medium" { 2 } else if text == "hard" { 3 } else { 0 }

## How many givens and signs a deal keeps, at most.
keep_target : U64 -> U64
keep_target = |level| if level == 1 { 28 } else if level == 2 { 22 } else { 16 }

## A fresh game: the seed also picks the difficulty, so every level is
## reachable from the seed alone. `new <seed> <level>` picks it directly.
init : U64 -> Model
init = |seed| deal(seed, level_for_seed(seed))

level_for_seed : U64 -> U64
level_for_seed = |seed| 1 + seed % 3

deal : U64, U64 -> Model
deal = |seed, level| {
    solution = solved_grid(seed)
    order = shuffle(range(0, 65), rng_next(U64.bitwise_xor(seed, 6364136223846793005)))
    fresh(seed, level, solution, carve(full_puzzle(solution), order.items, keep_target(level)))
}

## The start of a game from its clues. Reset and restore rebuild from the
## clues, so they never repeat the carving search.
fresh : U64, U64, List(U64), Puzzle -> Model
fresh = |seed, level, solution, puzzle| {
    {
        seed,
        level,
        solution,
        givens: puzzle.givens,
        hs: puzzle.hs,
        vs: puzzle.vs,
        cells: puzzle.givens,
        notes: List.repeat(0, 25),
        selected: no_cell,
        mistakes: 0,
        history: [],
        won: Bool.False,
    }
}

puzzle_of : Model -> Puzzle
puzzle_of = |model| { givens: model.givens, hs: model.hs, vs: model.vs }

## A complete Latin square: a cyclic square under seeded digit relabelling
## and row and column shuffles, each of which keeps every line a
## permutation.
solved_grid : U64 -> List(U64)
solved_grid = |seed| {
    digits = shuffle(range(0, 5), rng_next(U64.bitwise_xor(seed, 11400714819323198485)))
    rows = shuffle(range(0, 5), digits.state)
    cols = shuffle(range(0, 5), rows.state)
    pick = |perm, i| List.get(perm, i) ?? 0
    List.map(range(0, 25), |i| pick(digits.items, (pick(rows.items, i / 5) + pick(cols.items, i % 5)) % 5) + 1)
}

h_pair : U64 -> Pair
h_pair = |k| {
    a = (k / 4) * 5 + k % 4
    { a, b: a + 1 }
}

v_pair : U64 -> Pair
v_pair = |k| { a: k, b: k + 5 }

sign_of : List(U64), Pair -> U64
sign_of = |grid, p| if (List.get(grid, p.a) ?? 0) < (List.get(grid, p.b) ?? 0) { 1 } else { 2 }

## Every cell given and every sign shown.
full_puzzle : List(U64) -> Puzzle
full_puzzle = |solution| {
    givens: solution,
    hs: List.map(range(0, 20), |k| sign_of(solution, h_pair(k))),
    vs: List.map(range(0, 20), |k| sign_of(solution, v_pair(k))),
}

## Items 0 to 24 are givens, 25 to 44 horizontal signs and 45 to 64
## vertical signs.
without : Puzzle, U64 -> Puzzle
without = |p, item| {
    if item < 25 {
        { ..p, givens: set_at(p.givens, item, 0) }
    } else if item < 45 {
        { ..p, hs: set_at(p.hs, item - 25, 0) }
    } else {
        { ..p, vs: set_at(p.vs, item - 45, 0) }
    }
}

item_count : Puzzle -> U64
item_count = |p| List.len(List.keep_if(List.concat(List.concat(p.givens, p.hs), p.vs), |v| v != 0))

## Remove givens and signs in the given order while the puzzle keeps one
## solution, until the target count is reached or nothing more can go.
carve : Puzzle, List(U64), U64 -> Puzzle
carve = |start, order, target| {
    done = List.fold(order, { puzzle: start, kept: 65 }, |acc, item| {
        if acc.kept <= target {
            acc
        } else {
            trial = without(acc.puzzle, item)
            if count_solutions(trial, 2) == 1 { { puzzle: trial, kept: acc.kept - 1 } } else { acc }
        }
    })
    done.puzzle
}

## ---- solution counter ----------------------------------------------------------

digit_list : List(U64)
digit_list = [1, 2, 3, 4, 5]

bit : U64 -> U64
bit = |d| List.get([1, 2, 4, 8, 16, 32], d) ?? 0

## The signs of a puzzle, listed per cell.
links : Puzzle -> List(List(Link))
links = |p| {
    with_h = List.fold(range(0, 20), no_links, |acc, k| add_link(acc, h_pair(k), List.get(p.hs, k) ?? 0))
    List.fold(range(0, 20), with_h, |acc, k| add_link(acc, v_pair(k), List.get(p.vs, k) ?? 0))
}

no_links : List(List(Link))
no_links = List.repeat([], 25)

add_link : List(List(Link)), Pair, U64 -> List(List(Link))
add_link = |acc, p, sign| {
    if sign == 0 {
        acc
    } else {
        a_less = sign == 1
        push_link(push_link(acc, p.a, { other: p.b, less: a_less }), p.b, { other: p.a, less: !a_less })
    }
}

push_link : List(List(Link)), U64, Link -> List(List(Link))
push_link = |lists, i, link| match List.set(lists, i, List.append(List.get(lists, i) ?? [], link)) {
    Ok(next) => next
    Err(_) => lists
}

## True when digit d sits on the right side of a sign whose other cell
## holds w; an empty other cell only rules out 5 for the smaller side and 1
## for the larger.
fits : U64, U64, Bool -> Bool
fits = |d, w, less| {
    if w == 0 {
        if less { d < 5 } else { d > 1 }
    } else if less {
        d < w
    } else {
        d > w
    }
}

line_cells : U64 -> List(U64)
line_cells = |i| {
    r = i / 5
    c = i % 5
    List.concat(List.map(range(0, 5), |k| r * 5 + k), List.map(range(0, 5), |k| k * 5 + c))
}

candidates : List(U64), List(List(Link)), U64 -> List(U64)
candidates = |grid, ls, i| {
    used = List.map(line_cells(i), |j| List.get(grid, j) ?? 0)
    mine = List.get(ls, i) ?? []
    List.keep_if(digit_list, |d| !(List.contains(used, d)) and List.all(mine, |l| fits(d, List.get(grid, l.other) ?? 0, l.less)))
}

## How many solutions the puzzle has, counting no further than `cap`.
count_solutions : Puzzle, U64 -> U64
count_solutions = |p, cap| count_with(p.givens, links(p), cap)

## Backtracking on the empty cell with the fewest candidates.
count_with : List(U64), List(List(Link)), U64 -> U64
count_with = |grid, ls, cap| {
    best = List.fold(range(0, 25), { idx: no_cell, cand: [], n: 9 }, |acc, i| {
        if acc.n <= 1 or (List.get(grid, i) ?? 0) != 0 {
            acc
        } else {
            cand = candidates(grid, ls, i)
            k = List.len(cand)
            if k < acc.n { { idx: i, cand, n: k } } else { acc }
        }
    })
    if best.idx == no_cell {
        if grid_ok(grid, ls) { 1 } else { 0 }
    } else if best.n == 0 {
        0
    } else {
        List.fold(best.cand, 0, |total, d| if total >= cap { total } else { total + count_with(set_at(grid, best.idx, d), ls, cap - total) })
    }
}

## ---- rules -----------------------------------------------------------------------

## The 8 other cells in cell i's row and column.
peers : U64 -> List(U64)
peers = |i| List.keep_if(line_cells(i), |j| j != i)

## True when the digit in cell i repeats in its row or column, or breaks a
## sign with a filled neighbour.
conflicted : List(U64), List(List(Link)), U64 -> Bool
conflicted = |cells, ls, i| {
    v = List.get(cells, i) ?? 0
    repeats = List.any(peers(i), |j| (List.get(cells, j) ?? 0) == v)
    broken = List.any(List.get(ls, i) ?? [], |l| {
        w = List.get(cells, l.other) ?? 0
        holds = if l.less { v < w } else { v > w }
        w != 0 and !holds
    })
    v != 0 and (repeats or broken)
}

conflicts : List(U64), List(List(Link)) -> List(U64)
conflicts = |cells, ls| List.keep_if(range(0, 25), |i| conflicted(cells, ls, i))

## Every cell filled and nothing clashes.
grid_ok : List(U64), List(List(Link)) -> Bool
grid_ok = |cells, ls| List.all(cells, |v| v >= 1 and v <= 5) and List.is_empty(conflicts(cells, ls))

## ---- moves -----------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = lower(List.get(args, 0) ?? "")
    if command == "reset" and List.len(args) == 1 {
        if List.is_empty(model.history) { model } else { fresh(model.seed, model.level, model.solution, puzzle_of(model)) }
    } else if command == "new" and (List.len(args) == 2 or List.len(args) == 3) {
        new_game(model, List.get(args, 1) ?? "", lower(List.get(args, 2) ?? "easy"))
    } else if command == "" {
        model
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else if List.len(args) == 1 {
        shorthand(model, command)
    } else {
        apply_move(model, Str.join_with(List.map(args, lower), " "))
    }
}

new_game : Model, Str, Str -> Model
new_game = |model, seed_text, level_text| match U64.from_str(seed_text) {
    Ok(seed) => {
        level = level_of(level_text)
        if level == 0 { model } else { deal(seed, level) }
    }
    Err(_) => model
}

## One-word moves on the selected cell: a digit places it, 0 or . clears
## it, and n followed by a digit toggles that pencil candidate.
shorthand : Model, Str -> Model
shorthand = |model, word| {
    if model.selected == no_cell {
        model
    } else {
        spot = "${(model.selected / 5 + 1).to_str()} ${(model.selected % 5 + 1).to_str()}"
        bytes = Str.to_utf8(word)
        if word == "0" or word == "." {
            apply_move(model, "clear ${spot}")
        } else if List.len(bytes) == 1 and is_digit_text(word) {
            apply_move(model, "place ${spot} ${word}")
        } else if List.len(bytes) == 2 and (List.first(bytes) ?? 0) == 110 {
            rest = Str.from_utf8(List.drop_first(bytes, 1)) ?? ""
            if is_digit_text(rest) { apply_move(model, "note ${spot} ${rest}") } else { model }
        } else {
            model
        }
    }
}

is_digit_text : Str -> Bool
is_digit_text = |text| match U64.from_str(text) {
    Ok(d) => d >= 1 and d <= 5 and List.len(Str.to_utf8(text)) == 1
    Err(_) => Bool.False
}

## Apply one canonical move and record it, or return the model unchanged.
apply_move : Model, Str -> Model
apply_move = |model, move| {
    if model.won {
        model
    } else {
        match next_state(model, move) {
            Ok(next) => { ..next, history: List.append(model.history, move) }
            Err(_) => model
        }
    }
}

next_state : Model, Str -> Try(Model, [Illegal])
next_state = |model, move| {
    args = Str.split_on(move, " ")
    command = List.get(args, 0) ?? ""
    r = coord(List.get(args, 1) ?? "")
    c = coord(List.get(args, 2) ?? "")
    i = r * 5 + c
    given = (List.get(model.givens, i) ?? 0) != 0
    current = List.get(model.cells, i) ?? 0
    note = List.get(model.notes, i) ?? 0
    if r >= 5 or c >= 5 {
        Err(Illegal)
    } else if command == "select" and List.len(args) == 3 {
        if i == model.selected { Err(Illegal) } else { Ok({ ..model, selected: i }) }
    } else if command == "place" and List.len(args) == 4 {
        d_text = List.get(args, 3) ?? ""
        d = U64.from_str(d_text) ?? 0
        if given or !(is_digit_text(d_text)) or current == d {
            Err(Illegal)
        } else {
            ls = links(puzzle_of(model))
            cells = set_at(model.cells, i, d)
            mistake = conflicted(cells, ls, i)
            Ok({ ..model, cells, notes: set_at(model.notes, i, 0), mistakes: if mistake { model.mistakes + 1 } else { model.mistakes }, won: grid_ok(cells, ls) })
        }
    } else if command == "note" and List.len(args) == 4 {
        d_text = List.get(args, 3) ?? ""
        d = U64.from_str(d_text) ?? 0
        if given or current != 0 or !(is_digit_text(d_text)) {
            Err(Illegal)
        } else {
            Ok({ ..model, notes: set_at(model.notes, i, U64.bitwise_xor(note, bit(d))) })
        }
    } else if command == "clear" and List.len(args) == 3 {
        if given {
            Err(Illegal)
        } else if current != 0 {
            Ok({ ..model, cells: set_at(model.cells, i, 0) })
        } else if note != 0 {
            Ok({ ..model, notes: set_at(model.notes, i, 0) })
        } else {
            Err(Illegal)
        }
    } else {
        Err(Illegal)
    }
}

## A 1-based row or column number as a 0-based index, or 5 when invalid.
coord : Str -> U64
coord = |text| match U64.from_str(text) {
    Ok(v) => if v >= 1 and v <= 5 { v - 1 } else { 5 }
    Err(_) => 5
}

## A primary click selects a cell and a secondary click clears it; x is
## the column and y the row, both 0-based.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        button = string_field(event, "button")
        valid = string_field(event, "type") == "pointer" and string_field(event, "event") == "release" and bool_field(event, "is_click") and has_numeric_field(event, "x") and has_numeric_field(event, "y") and (button == "primary" or button == "secondary")
        x = number_field(event, "x")
        y = number_field(event, "y")
        if !valid or x >= 5 or y >= 5 {
            model
        } else {
            spot = "${(y + 1).to_str()} ${(x + 1).to_str()}"
            if button == "primary" { apply_move(model, "select ${spot}") } else { apply_move(model, "clear ${spot}") }
        }
    }
    Err(_) => model
}

## ---- views -----------------------------------------------------------------------

note_digits : U64 -> Str
note_digits = |mask| Str.join_with(List.map(List.keep_if(digit_list, |d| U64.bitwise_and(mask, bit(d)) != 0), |d| d.to_str()), "")

h_char : U64, Str -> Str
h_char = |sign, blank| if sign == 1 { "<" } else if sign == 2 { ">" } else { blank }

v_char : U64, Str -> Str
v_char = |sign, blank| if sign == 1 { "^" } else if sign == 2 { "v" } else { blank }

view : Model -> Str
view = |model| {
    bad = conflicts(model.cells, links(puzzle_of(model)))
    cell_text = |i| {
        v = List.get(model.cells, i) ?? 0
        shown = if v == 0 { "." } else { v.to_str() }
        if i == model.selected {
            "[${shown}]"
        } else if List.contains(bad, i) {
            " ${shown}!"
        } else {
            " ${shown} "
        }
    }
    row_line = |r| {
        parts = List.map(range(0, 5), |c| {
            gap = if c < 4 { h_char(List.get(model.hs, r * 4 + c) ?? 0, " ") } else { "" }
            Str.concat(cell_text(r * 5 + c), gap)
        })
        "${(r + 1).to_str()} ${Str.join_with(parts, "")}"
    }
    sign_line = |r| {
        parts = List.map(range(0, 5), |c| " ${v_char(List.get(model.vs, r * 5 + c) ?? 0, " ")} ")
        "  ${Str.join_with(parts, " ")}"
    }
    lines = List.fold(range(0, 5), [], |acc, r| {
        with_row = List.append(acc, row_line(r))
        if r < 4 { List.append(with_row, sign_line(r)) } else { with_row }
    })
    title = "FUTOSHIKI ${level_name(model.level)} seed=${model.seed.to_str()}"
    header = "   1   2   3   4   5"
    filled = List.len(List.keep_if(model.cells, |v| v != 0))
    status =
        if model.won {
            "SOLVED in ${List.len(model.history).to_str()} moves with ${model.mistakes.to_str()} mistakes"
        } else {
            "Filled ${filled.to_str()}/25 - mistakes ${model.mistakes.to_str()} - moves ${List.len(model.history).to_str()}"
        }
    selected_line =
        if model.selected == no_cell {
            "No cell selected"
        } else {
            notes = note_digits(List.get(model.notes, model.selected) ?? 0)
            given = (List.get(model.givens, model.selected) ?? 0) != 0
            kind = if given { "given" } else if notes == "" { "no notes" } else { "notes ${notes}" }
            "Selected row ${(model.selected / 5 + 1).to_str()} col ${(model.selected % 5 + 1).to_str()}: ${kind}"
        }
    help = "select|clear <row> <col>, place|note <row> <col> <1-5>, 1-5 or 0 or n<1-5> on the selected cell, reset, new <seed> [easy|medium|hard]"
    Str.join_with(List.concat(List.concat([title, header], lines), [status, selected_line, help]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

grid_rows : List(U64) -> List(Str)
grid_rows = |cells| List.map(range(0, 5), |r| Str.join_with(List.map(List.sublist(cells, { start: r * 5, len: 5 }), |v| if v == 0 { "." } else { v.to_str() }), ""))

## Horizontal signs as five rows of four characters: <, > or .
h_rows : List(U64) -> List(Str)
h_rows = |hs| List.map(range(0, 5), |r| Str.join_with(List.map(List.sublist(hs, { start: r * 4, len: 4 }), |s| h_char(s, ".")), ""))

## Vertical signs as four rows of five characters: ^, v or .
v_rows : List(U64) -> List(Str)
v_rows = |vs| List.map(range(0, 4), |r| Str.join_with(List.map(List.sublist(vs, { start: r * 5, len: 5 }), |s| v_char(s, ".")), ""))

## The public projection: the givens and signs, the player's digits and
## notes, and which cells clash. The solution itself is never included.
records : Model -> Str
records = |model| encode(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("futoshiki") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "level", value: RocJson.String(level_name(model.level)) },
        { key: "givens", value: json_strings(grid_rows(model.givens)) },
        { key: "h_signs", value: json_strings(h_rows(model.hs)) },
        { key: "v_signs", value: json_strings(v_rows(model.vs)) },
        { key: "cells", value: json_strings(grid_rows(model.cells)) },
        { key: "notes", value: json_strings(List.map(model.notes, note_digits)) },
        { key: "selected", value: RocJson.Number(model.selected.to_str()) },
        { key: "conflicts", value: RocJson.Array(List.map(conflicts(model.cells, links(puzzle_of(model))), |i| RocJson.Number(i.to_str()))) },
        { key: "mistakes", value: RocJson.Number(model.mistakes.to_str()) },
        { key: "moves", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("futoshiki") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "outcome", value: RocJson.String(if model.won { "won" } else { "in_progress" }) },
                { key: "summary", value: RocJson.String("${level_name(model.level)} in ${List.len(model.history).to_str()} moves, ${model.mistakes.to_str()} mistakes") },
            ]),
        },
    ]),
)

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: seed and level fix the solution, the clues
## are saved as they are, and the history replays the moves. Cells,
## mistakes and won are kept as checks.
snapshot : Model -> Str
snapshot = |model| snapshot_of(model, puzzle_of(model))

snapshot_of : Model, Puzzle -> Str
snapshot_of = |model, puzzle| encode(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "level", value: RocJson.String(level_name(model.level)) },
        { key: "givens", value: json_strings(grid_rows(puzzle.givens)) },
        { key: "h_signs", value: json_strings(h_rows(puzzle.hs)) },
        { key: "v_signs", value: json_strings(v_rows(puzzle.vs)) },
        { key: "history", value: json_strings(model.history) },
        { key: "cells", value: json_strings(grid_rows(model.cells)) },
        { key: "mistakes", value: RocJson.Number(model.mistakes.to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
    ]),
)

## True when every given and sign agrees with the solution and the clues
## leave exactly one solution.
clues_fit : List(U64), Puzzle -> Bool
clues_fit = |solution, p| {
    shapes = List.len(p.givens) == 25 and List.len(p.hs) == 20 and List.len(p.vs) == 20
    givens_agree = List.all(range(0, 25), |i| {
        v = List.get(p.givens, i) ?? 0
        v == 0 or v == (List.get(solution, i) ?? 0)
    })
    signs_agree = List.all(range(0, 20), |k| {
        h = List.get(p.hs, k) ?? 0
        v = List.get(p.vs, k) ?? 0
        (h == 0 or h == sign_of(solution, h_pair(k))) and (v == 0 or v == sign_of(solution, v_pair(k)))
    })
    shapes and givens_agree and signs_agree and count_solutions(p, 2) == 1
}

## Rebuild from the seed's solution and the saved clues, then replay. The
## clues must agree with that solution and have one solution. Any move
## that does not apply, or a check field that disagrees with the replay,
## restores a fresh seed-zero game.
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        level = level_of(string_field(doc, "level"))
        well_formed = number_field(doc, "version") == 1 and has_numeric_field(doc, "seed") and level != 0
        if !well_formed {
            init(0)
        } else {
            seed = number_field(doc, "seed")
            solution = solved_grid(seed)
            puzzle = {
                givens: parse_grid(strings_field(doc, "givens")),
                hs: parse_signs(strings_field(doc, "h_signs"), 5, 20, 60, 62),
                vs: parse_signs(strings_field(doc, "v_signs"), 4, 20, 94, 118),
            }
            if !(clues_fit(solution, puzzle)) {
                init(0)
            } else {
                base = fresh(seed, level, solution, puzzle)
                replayed = List.fold(strings_field(doc, "history"), { model: base, ok: Bool.True }, |acc, move| {
                    next = apply_move(acc.model, move)
                    { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
                })
                m = replayed.model
                consistent = replayed.ok and strings_field(doc, "cells") == grid_rows(m.cells) and has_numeric_field(doc, "mistakes") and number_field(doc, "mistakes") == m.mistakes and bool_field(doc, "won") == m.won
                if consistent { m } else { init(0) }
            }
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

## Five rows of five characters, digits 1 to 5 or "." for blank, as 25
## cells; any other shape gives an empty list.
parse_grid : List(Str) -> List(U64)
parse_grid = |rows| {
    bytes = List.fold(rows, [], |acc, row| List.concat(acc, Str.to_utf8(row)))
    ok = List.len(rows) == 5 and List.len(bytes) == 25 and List.all(bytes, |b| b == 46 or (b >= 49 and b <= 53))
    if ok { List.map(bytes, |b| if b == 46 { 0 } else { b.to_u64() - 48 }) } else { [] }
}

## Sign rows: "." for none, `low` for sign 1 and `high` for sign 2; any
## other shape gives an empty list.
parse_signs : List(Str), U64, U64, U8, U8 -> List(U64)
parse_signs = |rows, row_count, count, low, high| {
    bytes = List.fold(rows, [], |acc, row| List.concat(acc, Str.to_utf8(row)))
    ok = List.len(rows) == row_count and List.len(bytes) == count and List.all(bytes, |b| b == 46 or b == low or b == high)
    if ok { List.map(bytes, |b| if b == low { 1 } else if b == high { 2 } else { 0 }) } else { [] }
}

range : U64, U64 -> List(U64)
range = |a, b| if b <= a { [] } else { List.map_with_index(List.repeat(0, b - a), |_z, i| a + i) }

lower : Str -> Str
lower = |s| match Str.from_utf8(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) {
    Ok(t) => t
    Err(_) => ""
}

set_at : List(U64), U64, U64 -> List(U64)
set_at = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

json_strings : List(Str) -> RocJson
json_strings = |items| RocJson.Array(List.map(items, |text| RocJson.String(text)))
encode = |json| match RocJson.encode(json) { Ok(text) => text Err(_) => "{}" }
field = |json, key| match RocJson.get(json, key) { Ok(value) => value Err(_) => RocJson.Null }
string_value = |json| match RocJson.as_string(json) { Ok(value) => value Err(_) => "" }
string_field = |json, key| string_value(field(json, key))
bool_field = |json, key| match RocJson.as_bool(field(json, key)) { Ok(value) => value Err(_) => Bool.False }
has_numeric_field = |json, key| match RocJson.as_number(field(json, key)) {
    Ok(text) => match U64.from_str(text) { Ok(_) => Bool.True Err(_) => Bool.False }
    Err(_) => Bool.False
}
number_value = |json| match RocJson.as_number(json) { Ok(text) => match U64.from_str(text) { Ok(n) => n Err(_) => 0 } Err(_) => 0 }
number_field = |json, key| number_value(field(json, key))
strings_field = |json, key| match RocJson.as_array(field(json, key)) { Ok(values) => List.map(values, string_value) Err(_) => [] }

## ---- deterministic test oracle -------------------------------------------------

## One `place` per empty cell, in reading order, from the solution.
solving_moves : Model -> List(Str)
solving_moves = |model| {
    empty = List.keep_if(range(0, 25), |i| (List.get(model.givens, i) ?? 0) == 0)
    List.map(empty, |i| "place ${(i / 5 + 1).to_str()} ${(i % 5 + 1).to_str()} ${(List.get(model.solution, i) ?? 0).to_str()}")
}

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

click : Str, U64, U64 -> Str
click = |button, x, y| "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"${button}\",\"is_click\":true,\"x\":${x.to_str()},\"y\":${y.to_str()}}"

## The first item that passes, or the fallback.
first_where : List(U64), U64, (U64 -> Bool) -> U64
first_where = |items, fallback, pass| List.fold(items, { found: Bool.False, value: fallback }, |acc, k| if !acc.found and pass(k) { { found: Bool.True, value: k } } else { acc }).value

## The first empty cell, 1-based, with its index.
first_empty : Model -> { r : U64, c : U64, i : U64 }
first_empty = |model| {
    i = first_where(range(0, 25), 25, |k| (List.get(model.givens, k) ?? 0) == 0)
    { r: i / 5 + 1, c: i % 5 + 1, i }
}

blank_puzzle : Puzzle
blank_puzzle = { givens: List.repeat(0, 25), hs: List.repeat(0, 20), vs: List.repeat(0, 20) }

## Solved grids are Latin squares, and differ by seed.
expect List.all(range(0, 12), |s| grid_ok(solved_grid(s), no_links))
expect solved_grid(1) != solved_grid(2)

## The counter: the full clue set has one solution, no clues many, and
## clashing clues none.
expect count_solutions(full_puzzle(solved_grid(4)), 2) == 1
expect count_solutions(blank_puzzle, 2) == 2
expect count_solutions({ ..blank_puzzle, givens: set_at(set_at(List.repeat(0, 25), 0, 3), 1, 3) }, 2) == 0
expect count_solutions({ ..blank_puzzle, hs: set_at(List.repeat(0, 20), 0, 1), givens: set_at(List.repeat(0, 25), 0, 5) }, 2) == 0

## Deal determinism, clue targets, agreement with the solution and one
## solution at every level.
expect deal(11, 2) == deal(11, 2)
expect init(3) == deal(3, 1) and level_for_seed(4) == 2 and level_for_seed(5) == 3
expect {
    games = List.map([1, 2, 3], |level| deal(7, level))
    counts = List.map(games, |g| item_count(puzzle_of(g)))
    List.all(games, |g| clues_fit(g.solution, puzzle_of(g))) and counts == [28, 22, 16]
}

## Illegal moves leave the state unchanged.
expect {
    g = deal(1, 2)
    gi = first_where(range(0, 25), 0, |k| (List.get(g.givens, k) ?? 0) != 0)
    given_spot = "${(gi / 5 + 1).to_str()} ${(gi % 5 + 1).to_str()}"
    e = first_empty(g)
    spot = "${e.r.to_str()} ${e.c.to_str()}"
    List.all(
        [
            "place ${given_spot} 1",
            "clear ${given_spot}",
            "note ${given_spot} 2",
            "place 0 1 3",
            "place 6 1 3",
            "place ${spot} 0",
            "place ${spot} 6",
            "place ${spot} x",
            "note ${spot} 12",
            "clear ${spot}",
            "place ${spot}",
            "5",
            "n5",
            "dance",
            "new x",
            "new 1 expert",
            "reset",
            "{\"type\":\"pointer\"}",
        ],
        |bad| update(g, 0, bad) == g,
    )
}

## Moves, shorthand on the selection, notes and pointer clicks.
expect {
    g = deal(1, 1)
    e = first_empty(g)
    spot = "${e.r.to_str()} ${e.c.to_str()}"
    a = update(g, 0, "select ${spot}")
    b = update(a, 0, "n4")
    c = update(b, 0, "N2")
    d = update(c, 0, "n4")
    placed = update(d, 0, "3")
    cleared = update(placed, 0, "0")
    a.selected == e.i
    and (List.get(d.notes, e.i) ?? 0) == bit(2)
    and (List.get(placed.cells, e.i) ?? 0) == 3
    and (List.get(placed.notes, e.i) ?? 0) == 0
    and (List.get(cleared.cells, e.i) ?? 0) == 0
    and cleared.history == ["select ${spot}", "note ${spot} 4", "note ${spot} 2", "note ${spot} 4", "place ${spot} 3", "clear ${spot}"]
    and update(a, 0, "select ${spot}") == a
    and update(a, 0, "n6") == a
}
expect {
    g = deal(1, 1)
    e = first_empty(g)
    a = update(g, 0, click("primary", e.c - 1, e.r - 1))
    b = update(a, 0, "place ${e.r.to_str()} ${e.c.to_str()} 3")
    c = update(b, 0, click("secondary", e.c - 1, e.r - 1))
    a.selected == e.i and (List.get(c.cells, e.i) ?? 9) == 0 and update(g, 0, click("middle", 0, 0)) == g and update(g, 0, click("primary", 5, 0)) == g
}

## A repeated digit and a broken sign each count as a mistake and are
## highlighted; a placement that keeps the sign is fine.
expect {
    g = fresh(0, 1, solved_grid(0), { ..blank_puzzle, hs: set_at(List.repeat(0, 20), 0, 1) })
    a = update(g, 0, "place 1 1 3")
    broken = update(a, 0, "place 1 2 2")
    kept = update(a, 0, "place 1 2 4")
    repeat = update(a, 0, "place 2 1 3")
    a.mistakes == 0
    and broken.mistakes == 1
    and conflicts(broken.cells, links(puzzle_of(broken))) == [0, 1]
    and Str.contains(view(broken), "!")
    and kept.mistakes == 0
    and repeat.mistakes == 1
    and Str.contains(view(g), " .   . ")
    and Str.contains(view(g), " . < . ")
}

## Win detection at every level, with no moves after the win.
expect List.all([1, 2, 3], |level| {
    g = deal(9, level)
    moves = solving_moves(g)
    done = play(g, moves)
    done.won and done.mistakes == 0 and !(play(g, List.drop_last(moves, 1)).won) and update(done, 0, "clear 1 1") == done
})

## Snapshot and restore round-trip at every step, and a restored game
## finishes the same way.
expect {
    g = deal(13, 1)
    e = first_empty(g)
    spot = "${e.r.to_str()} ${e.c.to_str()}"
    moves = List.concat(["select ${spot}", "note ${spot} 1", "place ${spot} 5", "clear ${spot}"], List.take_first(solving_moves(g), 6))
    steps = List.fold(moves, [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    done = play(g, solving_moves(g))
    List.all(List.append(steps, done), |s| restore(snapshot(s)) == s) and done.won
}
expect {
    g = deal(21, 2)
    half = play(g, List.take_first(solving_moves(g), 6))
    rest = List.drop_first(solving_moves(g), 6)
    play(restore(snapshot(half)), rest) == play(half, rest) and play(half, rest).won
}
expect restore("not json") == init(0)
expect {
    start = deal(2, 1)
    g = update(start, 0, List.first(solving_moves(start)) ?? "")
    restore(snapshot({ ..g, won: Bool.True })) == init(0) and restore(snapshot({ ..g, mistakes: 3 })) == init(0)
}
expect {
    g = deal(2, 1)
    update(update(g, 0, "select 1 1"), 0, "reset") == g and update(g, 0, "new 4 medium") == deal(4, 2) and update(g, 0, "new 2") == g
}

## Forged clues: a sign that disagrees with the solution, clues that leave
## several solutions, or a malformed grid all restore a fresh game.
expect {
    g = deal(2, 2)
    p = puzzle_of(g)
    k = first_where(range(0, 20), 0, |j| (List.get(p.hs, j) ?? 0) != 0)
    flipped = set_at(p.hs, k, 3 - (List.get(p.hs, k) ?? 1))
    loose = { ..p, hs: List.repeat(0, 20), vs: List.repeat(0, 20) }
    restore(snapshot_of(g, { ..p, hs: flipped })) == init(0)
    and restore(snapshot_of(g, loose)) == init(0)
    and restore(snapshot_of(g, { ..p, givens: [1, 2, 3] })) == init(0)
    and restore(snapshot_of(g, p)) == g
}

## Hidden information: before the win, no record or view holds the
## solution beyond what the player has entered.
expect {
    g = deal(8, 2)
    steps = List.fold(List.drop_last(solving_moves(g), 1), [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    full = Str.join_with(grid_rows(g.solution), "")
    List.all(steps, |s| !(Str.contains(records(s), full)) and !(Str.contains(view(s), "SOLVED")) and !(Str.contains(records(s), "solution")))
}
expect {
    g = deal(0, 1)
    Str.contains(records(play(g, solving_moves(g))), "\"outcome\":\"won\"") and Str.contains(view(g), "FUTOSHIKI easy seed=0")
}
