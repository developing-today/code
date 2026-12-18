import lib.RocJson

# Killer Sudoku: a seeded 9x9 sudoku with cages. The seed shuffles bands, rows,
# stacks, columns and digits of a pattern grid into a hidden solution, grows
# cages of up to five orthogonally connected cells with no repeated digit and
# labels each with its total. Twelve cells are given at random, and a solver
# adds one more given wherever a second answer differs until the answer is
# unique. The player wins when every row, column, box and cage holds no
# repeated digit and every cage hits its total.

Cage : { cells : List(U64), target : U64 }

Puzzle : { solution : List(U8), owner : List(U8), cages : List(Cage), givens : List(Bool) }

## Solver state: the digits placed so far and the digits used in each row,
## column, box and cage, with each cage's running sum and empty count.
Grid : {
    vals : List(U8),
    rows : List(U64),
    cols : List(U64),
    boxes : List(U64),
    used : List(U64),
    sums : List(U64),
    empties : List(U64),
}

Undo : { cell : U64, value : U8, notes : U64 }

Command : [
    Reset,
    NewPuzzle,
    Set(U64, U8),
    SetSelected(U8),
    Note(U64, U64),
    Select(U64),
    UndoLast,
    Invalid,
]

Model : {
    seed : U64,
    puzzle : U64,
    solution : List(U8),
    owner : List(U8),
    cages : List(Cage),
    givens : List(Bool),
    values : List(U8),
    notes : List(U64),
    selected : U64,
    undo : List(Undo),
    moves : U64,
    won : Bool,
    message : Str,
    history : List(Str),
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

no_cell : U64
no_cell = 81

all_digits : U64
all_digits = 1022

help_line : Str
help_line = "B3 5 places a digit, B3 0 or clear B3 empties a cell, note B3 125 toggles pencil marks, select B3 then 5, undo, new, reset"

intro : Str
intro = "Fill every row, column and box with 1 to 9 so each cage adds up to its total without repeating a digit."

all_cells : List(U64)
all_cells = List.map_with_index(List.repeat(0, 81), |_zero, i| i)

nine : List(U64)
nine = List.map_with_index(List.repeat(0, 9), |_zero, i| i)

digits_1_to_9 : List(U8)
digits_1_to_9 = [1, 2, 3, 4, 5, 6, 7, 8, 9]

# --- the puzzle ------------------------------------------------------------------

init : U64 -> Model
init = |seed| puzzle_model(seed, seed)

puzzle_model : U64, U64 -> Model
puzzle_model = |seed, puzzle| {
    made = generate(puzzle)
    {
        seed: seed,
        puzzle: puzzle,
        solution: made.solution,
        owner: made.owner,
        cages: made.cages,
        givens: made.givens,
        values: List.map_with_index(made.solution, |d, c| if List.get(made.givens, c) ?? Bool.False { d } else { 0 }),
        notes: List.repeat(0, 81),
        selected: no_cell,
        undo: [],
        moves: 0,
        won: Bool.False,
        message: intro,
        history: [],
    }
}

box_of : U64 -> U64
box_of = |c| (c / 9 / 3) * 3 + (c % 9) / 3

bit : U8 -> U64
bit = |d| U64.shl_wrap(1, d)

has_bit : U64, U8 -> Bool
has_bit = |mask, d| U64.bitwise_and(mask, bit(d)) != 0

## A Fisher-Yates shuffle of 0..n-1 driven by xorshift.
shuffle : U64, U64 -> { order : List(U64), r : U64 }
shuffle = |n, start| {
    steps = List.map_with_index(List.repeat(0, n - 1), |_zero, k| n - 1 - k)
    List.fold(steps, { order: List.map_with_index(List.repeat(0, n), |_zero, i| i), r: start }, |acc, i| {
        r = xorshift(acc.r)
        j = r % (i + 1)
        a = List.get(acc.order, i) ?? 0
        b = List.get(acc.order, j) ?? 0
        { order: set_at(set_at(acc.order, i, b), j, a), r: r }
    })
}

## Three shuffles of three, one after another.
three_shuffles : U64 -> { orders : List(List(U64)), r : U64 }
three_shuffles = |start| List.fold([0, 1, 2], { orders: [], r: start }, |acc, _k| {
    s = shuffle(3, acc.r)
    { orders: List.append(acc.orders, s.order), r: s.r }
})

make_solution : U64 -> { solution : List(U8), r : U64 }
make_solution = |start| {
    bands = shuffle(3, start)
    row_in = three_shuffles(bands.r)
    stacks = shuffle(3, row_in.r)
    col_in = three_shuffles(stacks.r)
    digit_order = shuffle(9, col_in.r)
    solution = List.map(all_cells, |c| {
        i = c / 9
        j = c % 9
        big_row = (List.get(bands.order, i / 3) ?? 0) * 3 + (List.get(List.get(row_in.orders, i / 3) ?? [], i % 3) ?? 0)
        big_col = (List.get(stacks.order, j / 3) ?? 0) * 3 + (List.get(List.get(col_in.orders, j / 3) ?? [], j % 3) ?? 0)
        ((List.get(digit_order.order, (3 * (big_row % 3) + big_row / 3 + big_col) % 9) ?? 0) + 1).to_u8_wrap()
    })
    { solution: solution, r: digit_order.r }
}

neighbours : U64 -> List(U64)
neighbours = |m| {
    x = m % 9
    y = m / 9
    right = if x < 8 { [m + 1] } else { [] }
    down = if y < 8 { [m + 9] } else { [] }
    left = if x > 0 { [m - 1] } else { [] }
    up = if y > 0 { [m - 9] } else { [] }
    List.concat(List.concat(right, down), List.concat(left, up))
}

## Cages of two to five cells grown from each free cell in reading order, never
## taking a cell whose digit the cage already holds. A cage with no free
## neighbour to take stays smaller, down to a single cell.
make_cages : List(U8), U64 -> { owner : List(U8), cages : List(Cage), r : U64 }
make_cages = |solution, start| {
    grown = List.fold(all_cells, { owner: List.repeat(255, 81), groups: [], r: start }, |acc, cell| {
        if (List.get(acc.owner, cell) ?? 0) != 255 {
            acc
        } else {
            r = xorshift(acc.r)
            roll = r % 20
            size = if roll < 7 { 2 } else if roll < 14 { 3 } else if roll < 18 { 4 } else { 5 }
            id = List.len(acc.groups).to_u8_wrap()
            out = grow(solution, { owner: set_at(acc.owner, cell, id), cells: [cell], r: r }, size, id)
            { owner: out.owner, groups: List.append(acc.groups, out.cells), r: out.r }
        }
    })
    cages = List.map(grown.groups, |cells| { cells: cells, target: List.fold(cells, 0, |s, k| s + (List.get(solution, k) ?? 0).to_u64()) })
    { owner: grown.owner, cages: cages, r: grown.r }
}

grow : List(U8), { owner : List(U8), cells : List(U64), r : U64 }, U64, U8 -> { owner : List(U8), cells : List(U64), r : U64 }
grow = |solution, state, size, id| {
    if List.len(state.cells) >= size {
        state
    } else {
        options = List.fold(state.cells, [], |acc, m|
            List.fold(neighbours(m), acc, |found, n| {
                digit = List.get(solution, n) ?? 0
                repeats = List.any(state.cells, |k| (List.get(solution, k) ?? 0) == digit)
                if (List.get(state.owner, n) ?? 0) == 255 and !List.contains(found, n) and !repeats { List.append(found, n) } else { found }
            }))
        if List.len(options) == 0 {
            state
        } else {
            r = xorshift(state.r)
            chosen = List.get(options, r % List.len(options)) ?? 0
            grow(solution, { owner: set_at(state.owner, chosen, id), cells: List.append(state.cells, chosen), r: r }, size, id)
        }
    }
}

## Twelve random givens, then one more at the first cell where a second answer
## differs from the solution, until the solver finds one answer.
generate : U64 -> Puzzle
generate = |puzzle| {
    solved_grid = make_solution(U64.bitwise_xor(puzzle, 2685821657736338717))
    caged = make_cages(solved_grid.solution, solved_grid.r)
    first_givens = place_givens(List.repeat(Bool.False, 81), caged.r, 0)
    base = { solution: solved_grid.solution, owner: caged.owner, cages: caged.cages, givens: first_givens }
    settle(base, 0)
}

place_givens : List(Bool), U64, U64 -> List(Bool)
place_givens = |givens, r, placed| {
    if placed >= 12 {
        givens
    } else {
        r1 = xorshift(r)
        c = r1 % 81
        if List.get(givens, c) ?? Bool.True { place_givens(givens, r1, placed) } else { place_givens(set_at(givens, c, Bool.True), r1, placed + 1) }
    }
}

settle : Puzzle, U64 -> Puzzle
settle = |made, round| {
    start = List.map_with_index(made.solution, |d, c| if List.get(made.givens, c) ?? Bool.False { d } else { 0 })
    found = solve(made, start)
    if round >= 81 or List.len(found) < 2 {
        made
    } else {
        first = List.get(found, 0) ?? []
        other = if first == made.solution { List.get(found, 1) ?? [] } else { first }
        differs = List.fold(all_cells, no_cell, |at, c| if at == no_cell and (List.get(other, c) ?? 0) != (List.get(made.solution, c) ?? 0) { c } else { at })
        settle({ ..made, givens: set_at(made.givens, differs, Bool.True) }, round + 1)
    }
}

# --- the solver --------------------------------------------------------------------

empty_grid : Puzzle -> Grid
empty_grid = |made| {
    vals: List.repeat(0, 81),
    rows: List.repeat(0, 9),
    cols: List.repeat(0, 9),
    boxes: List.repeat(0, 9),
    used: List.repeat(0, List.len(made.cages)),
    sums: List.repeat(0, List.len(made.cages)),
    empties: List.map(made.cages, |cage| List.len(cage.cells)),
}

or_at : List(U64), U64, U64 -> List(U64)
or_at = |masks, i, b| set_at(masks, i, U64.bitwise_or(List.get(masks, i) ?? 0, b))

put : Puzzle, Grid, U64, U8 -> Grid
put = |made, grid, c, d| {
    b = bit(d)
    o = (List.get(made.owner, c) ?? 0).to_u64()
    {
        vals: set_at(grid.vals, c, d),
        rows: or_at(grid.rows, c / 9, b),
        cols: or_at(grid.cols, c % 9, b),
        boxes: or_at(grid.boxes, box_of(c), b),
        used: or_at(grid.used, o, b),
        sums: set_at(grid.sums, o, (List.get(grid.sums, o) ?? 0) + d.to_u64()),
        empties: set_at(grid.empties, o, (List.get(grid.empties, o) ?? 1) - 1),
    }
}

start_grid : Puzzle, List(U8) -> Grid
start_grid = |made, vals| List.fold(all_cells, empty_grid(made), |grid, c| {
    d = List.get(vals, c) ?? 0
    if d == 0 { grid } else { put(made, grid, c, d) }
})

## The sums of the k smallest and the k largest digits in a mask.
extremes : U64, U64 -> { ok : Bool, lo : U64, hi : U64 }
extremes = |mask, k| {
    ds = List.map(List.keep_if(digits_1_to_9, |d| has_bit(mask, d)), |d| d.to_u64())
    n = List.len(ds)
    if n < k {
        { ok: Bool.False, lo: 0, hi: 0 }
    } else {
        lo = List.fold(List.take_first(ds, k), 0, |s, d| s + d)
        hi = List.fold(List.drop_first(ds, n - k), 0, |s, d| s + d)
        { ok: Bool.True, lo: lo, hi: hi }
    }
}

## The digits an empty cell can take: free in its row, column, box and cage,
## with the cage total still reachable by the cage's other empty cells.
candidates : Puzzle, Grid, U64 -> U64
candidates = |made, grid, c| {
    o = (List.get(made.owner, c) ?? 0).to_u64()
    in_cage = List.get(grid.used, o) ?? 0
    used = U64.bitwise_or(U64.bitwise_or(List.get(grid.rows, c / 9) ?? 0, List.get(grid.cols, c % 9) ?? 0), U64.bitwise_or(List.get(grid.boxes, box_of(c)) ?? 0, in_cage))
    target = (List.get(made.cages, o) ?? { cells: [], target: 0 }).target
    need = target - (List.get(grid.sums, o) ?? 0)
    k = (List.get(grid.empties, o) ?? 1) - 1
    List.fold(digits_1_to_9, 0, |out, d| {
        dv = d.to_u64()
        if has_bit(used, d) or dv > need {
            out
        } else if k == 0 {
            if need == dv { U64.bitwise_or(out, bit(d)) } else { out }
        } else {
            rest = need - dv
            e = extremes(U64.bitwise_xor(all_digits, U64.bitwise_or(in_cage, bit(d))), k)
            if e.ok and rest >= e.lo and rest <= e.hi { U64.bitwise_or(out, bit(d)) } else { out }
        }
    })
}

count_bits : U64 -> U64
count_bits = |mask| List.count_if(digits_1_to_9, |d| has_bit(mask, d))

## The first empty cell with the fewest candidates, stopping at one or none.
pick : Puzzle, Grid, U64, { cell : U64, mask : U64, n : U64 } -> { cell : U64, mask : U64, n : U64 }
pick = |made, grid, c, best| {
    if c >= 81 {
        best
    } else if (List.get(grid.vals, c) ?? 1) != 0 {
        pick(made, grid, c + 1, best)
    } else {
        m = candidates(made, grid, c)
        n = count_bits(m)
        if n < best.n {
            found = { cell: c, mask: m, n: n }
            if n <= 1 { found } else { pick(made, grid, c + 1, found) }
        } else {
            pick(made, grid, c + 1, best)
        }
    }
}

## Up to two complete answers.
solve : Puzzle, List(U8) -> List(List(U8))
solve = |made, vals| search(made, start_grid(made, vals), [])

search : Puzzle, Grid, List(List(U8)) -> List(List(U8))
search = |made, grid, found| {
    if List.len(found) >= 2 {
        found
    } else {
        best = pick(made, grid, 0, { cell: no_cell, mask: 0, n: 10 })
        if best.cell == no_cell {
            List.append(found, grid.vals)
        } else if best.n == 0 {
            found
        } else {
            List.fold(digits_1_to_9, found, |f, d|
                if List.len(f) >= 2 or !has_bit(best.mask, d) { f } else { search(made, put(made, grid, best.cell, d), f) })
        }
    }
}

# --- rules ---------------------------------------------------------------------------

owner_at : Model, U64 -> U8
owner_at = |model, cell| List.get(model.owner, cell) ?? 0

cage_of : Model, U64 -> Cage
cage_of = |model, cell| List.get(model.cages, owner_at(model, cell).to_u64()) ?? { cells: [], target: 0 }

sees : Model, U64, U64 -> Bool
sees = |model, a, b| a != b and (a / 9 == b / 9 or a % 9 == b % 9 or box_of(a) == box_of(b) or owner_at(model, a) == owner_at(model, b))

## A filled cell clashes when its digit appears again in its row, column, box
## or cage.
clashes : Model, U64 -> Bool
clashes = |model, cell| {
    v = List.get(model.values, cell) ?? 0
    if v == 0 {
        Bool.False
    } else {
        List.any(all_cells, |k| (List.get(model.values, k) ?? 0) == v and sees(model, cell, k))
    }
}

conflicts : Model -> U64
conflicts = |model| List.count_if(all_cells, |c| clashes(model, c))

filled : Model -> U64
filled = |model| List.count_if(model.values, |v| v != 0)

cage_sum : Model, Cage -> U64
cage_sum = |model, cage| List.fold(cage.cells, 0, |s, k| s + (List.get(model.values, k) ?? 0).to_u64())

solved : Model -> Bool
solved = |model| filled(model) == 81 and conflicts(model) == 0 and List.all(model.cages, |cage| cage_sum(model, cage) == cage.target)

is_given : Model, U64 -> Bool
is_given = |model, cell| List.get(model.givens, cell) ?? Bool.False

# --- commands --------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    command = parse_command(raw)
    next = apply(model, command)
    if next == model {
        model
    } else {
        match command {
            Reset => next
            _ => { ..next, history: List.append(model.history, canonical(model, command)) }
        }
    }
}

apply : Model, Command -> Model
apply = |model, command| match command {
    Reset => init(model.seed)
    NewPuzzle => {
        fresh = puzzle_model(model.seed, xorshift(model.puzzle))
        { ..fresh, message: "New puzzle." }
    }
    Set(cell, digit) => place(model, cell, digit)
    SetSelected(digit) => if model.selected == no_cell { model } else { place(model, model.selected, digit) }
    Note(cell, mask) => {
        current = List.get(model.notes, cell) ?? 0
        if model.won or (List.get(model.values, cell) ?? 0) != 0 {
            model
        } else {
            entry = { cell: cell, value: 0, notes: current }
            toggled = U64.bitwise_xor(current, mask)
            { ..model, notes: set_at(model.notes, cell, toggled), undo: List.append(model.undo, entry), message: "Pencil marks in ${cell_name(cell)}: ${mask_digits(toggled)}." }
        }
    }
    Select(cell) => if cell == model.selected { model } else { { ..model, selected: cell, message: "Selected ${cell_name(cell)}." } }
    UndoLast =>
        if model.won {
            model
        } else {
            match List.last(model.undo) {
                Ok(entry) => {
                    values = set_at(model.values, entry.cell, entry.value)
                    notes = set_at(model.notes, entry.cell, entry.notes)
                    { ..model, values: values, notes: notes, undo: List.drop_last(model.undo, 1), message: "Undid the last change to ${cell_name(entry.cell)}." }
                }
                Err(_) => model
            }
        }
    Invalid => model
}

## Writes a digit (or 0 to clear) into a cell, unless the puzzle is solved,
## the cell is given or it already holds the digit.
place : Model, U64, U8 -> Model
place = |model, cell, digit| {
    old = List.get(model.values, cell) ?? 0
    if model.won or is_given(model, cell) or old == digit {
        model
    } else {
        entry = { cell: cell, value: old, notes: List.get(model.notes, cell) ?? 0 }
        placed = { ..model, values: set_at(model.values, cell, digit), undo: List.append(model.undo, entry), moves: model.moves + 1 }
        name = cell_name(cell)
        if solved(placed) {
            { ..placed, won: Bool.True, message: "Solved in ${placed.moves.to_str()} moves." }
        } else if digit == 0 {
            { ..placed, message: "Cleared ${name}." }
        } else if clashes(placed, cell) {
            { ..placed, message: "${name} is ${digit.to_str()}, which repeats in its row, column, box or cage." }
        } else {
            { ..placed, message: "${name} is ${digit.to_str()}." }
        }
    }
}

canonical : Model, Command -> Str
canonical = |model, command| match command {
    Reset => "reset"
    NewPuzzle => "new"
    Set(cell, digit) => "${cell_name(cell)} ${digit.to_str()}"
    SetSelected(digit) => "${cell_name(model.selected)} ${digit.to_str()}"
    Note(cell, mask) => "note ${cell_name(cell)} ${mask_digits(mask)}"
    Select(cell) => "select ${cell_name(cell)}"
    UndoLast => "undo"
    Invalid => ""
}

cell_name : U64 -> Str
cell_name = |cell| {
    letter = bytes_to_str([(cell / 9 + 65).to_u8_wrap()], "?")
    "${letter}${(cell % 9 + 1).to_str()}"
}

mask_digits : U64 -> Str
mask_digits = |mask| {
    ds = List.keep_if(digits_1_to_9, |d| has_bit(mask, d))
    if List.len(ds) == 0 { "none" } else { Str.join_with(List.map(ds, |d| d.to_str()), "") }
}

## A cell name such as b3: row letter a-i, then column 1-9.
parse_cell : Str -> U64
parse_cell = |word| {
    bytes = Str.to_utf8(word)
    letter = List.get(bytes, 0) ?? 0
    digit = List.get(bytes, 1) ?? 0
    if List.len(bytes) == 2 and letter >= 97 and letter <= 105 and digit >= 49 and digit <= 57 {
        (letter - 97).to_u64() * 9 + (digit - 49).to_u64()
    } else {
        no_cell
    }
}

## A single digit 0-9, or 10 when the word is anything else.
parse_digit : Str -> U8
parse_digit = |word| {
    bytes = Str.to_utf8(word)
    d = List.get(bytes, 0) ?? 0
    if List.len(bytes) == 1 and d >= 48 and d <= 57 { d - 48 } else { 10 }
}

## Pencil digits 1-9 as a bit mask (bit d for digit d), or 0 when any
## character is not such a digit.
parse_mask : Str -> U64
parse_mask = |word| {
    bytes = Str.to_utf8(word)
    good = List.len(bytes) >= 1 and List.len(bytes) <= 9 and List.all(bytes, |b| b >= 49 and b <= 57)
    if good { List.fold(bytes, 0, |m, b| U64.bitwise_or(m, bit(b - 48))) } else { 0 }
}

parse_command : Str -> Command
parse_command = |raw| {
    if Str.count_utf8_bytes(raw) > 200 {
        Invalid
    } else {
        text = lower_ascii(Str.trim(raw))
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        count = List.len(args)
        first = List.get(args, 0) ?? ""
        second = List.get(args, 1) ?? ""
        third = List.get(args, 2) ?? ""
        if Str.starts_with(text, "{") {
            event(raw)
        } else if text == "reset" {
            Reset
        } else if text == "new" {
            NewPuzzle
        } else if text == "undo" {
            UndoLast
        } else if count == 1 and parse_digit(first) <= 9 {
            SetSelected(parse_digit(first))
        } else if count == 2 and parse_cell(first) != no_cell and parse_digit(second) <= 9 {
            Set(parse_cell(first), parse_digit(second))
        } else if count == 2 and first == "clear" and parse_cell(second) != no_cell {
            Set(parse_cell(second), 0)
        } else if count == 2 and first == "select" and parse_cell(second) != no_cell {
            Select(parse_cell(second))
        } else if count == 3 and first == "note" and parse_cell(second) != no_cell and parse_mask(third) != 0 {
            Note(parse_cell(second), parse_mask(third))
        } else {
            Invalid
        }
    }
}

## A primary click on a grid cell of the text view selects it.
event : Str -> Command
event = |raw| match RocJson.decode(raw) {
    Ok(doc) => {
        valid = string_field(doc, "type") == "pointer" and string_field(doc, "event") == "release" and string_field(doc, "button") == "primary" and bool_field(doc, "is_click") and has_numeric_field(doc, "x") and has_numeric_field(doc, "y")
        x = number_field(doc, "x")
        y = number_field(doc, "y")
        if valid and x >= 2 and y >= 2 and (x - 2) / 4 < 9 and (y - 2) / 3 < 9 {
            Select(((y - 2) / 3) * 9 + (x - 2) / 4)
        } else {
            Invalid
        }
    }
    Err(_) => Invalid
}

# --- views and records ---------------------------------------------------------------

pad : Str, U64 -> Str
pad = |text, width| {
    n = Str.count_utf8_bytes(text)
    if n >= width { text } else { "${text}${Str.join_with(List.repeat(" ", width - n), "")}" }
}

## The line above grid row r (0 to 9): cage edges as --- (=== on a box edge),
## box edges inside a cage as " . ".
border : Model, U64 -> Str
border = |model, r| {
    parts = List.map(nine, |c| {
        cell = r * 9 + c
        cage_edge = r == 0 or r == 9 or owner_at(model, cell) != owner_at(model, cell - 9)
        box_edge = r % 3 == 0
        segment = if cage_edge and box_edge { "===" } else if cage_edge { "---" } else if box_edge { " . " } else { "   " }
        "+${segment}"
    })
    "  ${Str.join_with(parts, "")}+"
}

## The edge left of a cell: # for a cage and box edge, | for a cage edge, :
## for a box edge inside a cage.
wall : Model, U64 -> Str
wall = |model, cell| {
    x = cell % 9
    cage_edge = x == 0 or owner_at(model, cell) != owner_at(model, cell - 1)
    box_edge = x % 3 == 0
    if cage_edge and box_edge { "#" } else if cage_edge { "|" } else if box_edge { ":" } else { " " }
}

label_at : Model, U64 -> Str
label_at = |model, cell| {
    cage = cage_of(model, cell)
    if (List.first(cage.cells) ?? no_cell) == cell { cage.target.to_str() } else { "" }
}

value_text : Model, U64 -> Str
value_text = |model, cell| {
    v = List.get(model.values, cell) ?? 0
    shown = if v == 0 { "." } else { v.to_str() }
    if cell == model.selected { "[${shown}]" } else if is_given(model, cell) { "(${shown})" } else { " ${shown} " }
}

grid_lines : Model -> List(Str)
grid_lines = |model| {
    header = "  ${Str.join_with(List.map(nine, |c| "  ${(c + 1).to_str()} "), "")}"
    rows = List.fold(nine, [], |acc, r| {
        cells = List.map(nine, |c| r * 9 + c)
        labels = Str.join_with(List.map(cells, |cell| "${wall(model, cell)}${pad(label_at(model, cell), 3)}"), "")
        values = Str.join_with(List.map(cells, |cell| "${wall(model, cell)}${value_text(model, cell)}"), "")
        letter = bytes_to_str([(r + 65).to_u8_wrap()], "?")
        List.concat(acc, [border(model, r), "  ${labels}#", "${letter} ${values}#"])
    })
    List.concat(List.concat([header], rows), [border(model, 9)])
}

## The running total of the selected cell's cage, and its pencil marks.
cage_line : Model -> Str
cage_line = |model| {
    if model.selected == no_cell {
        "Select a cell to see its cage total."
    } else {
        cage = cage_of(model, model.selected)
        done = List.count_if(cage.cells, |k| (List.get(model.values, k) ?? 0) != 0)
        marks = List.get(model.notes, model.selected) ?? 0
        note_part = if marks == 0 { "" } else { " · Notes ${mask_digits(marks)}" }
        "Cage of ${cell_name(model.selected)}: ${cage_sum(model, cage).to_str()} of ${cage.target.to_str()}, ${done.to_str()} of ${List.len(cage.cells).to_str()} cells filled${note_part}"
    }
}

view : Model -> Str
view = |model| {
    state = if model.won { "solved" } else { "playing" }
    title = "KILLER SUDOKU 9x9  seed=${model.seed.to_str()}  puzzle ${model.puzzle.to_str()}  ${state}"
    status = "Filled ${filled(model).to_str()}/81 · Conflicts ${conflicts(model).to_str()} · Moves ${model.moves.to_str()}"
    "${title}\n${Str.join_with(grid_lines(model), "\n")}\n${status}\n${cage_line(model)}\n${model.message}\n${help_line}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

note_text : U64 -> Str
note_text = |marks| if marks == 0 { "" } else { mask_digits(marks) }

## A deterministic digest of the puzzle and the player's grid.
hash : Model -> U64
hash = |model| {
    won_flag = if model.won { 1 } else { 0 }
    words = List.concat(List.concat(List.map(model.values, |v| v.to_u64()), model.notes), [model.selected, won_flag])
    List.fold(words, xorshift(U64.bitwise_xor(model.puzzle, 6364136223846793005)), |h, w| xorshift(U64.bitwise_xor(h, w)))
}

cage_text : Model, Cage -> Str
cage_text = |model, cage| "${Str.join_with(List.map(cage.cells, cell_name), " ")}: ${cage_sum(model, cage).to_str()}/${cage.target.to_str()}"

## Public records hold the cages, the givens and the player's grid, never the
## solution.
records : Model -> Str
records = |model| {
    selected = if model.selected == no_cell { RocJson.Null } else { RocJson.String(cell_name(model.selected)) }
    outcome = if model.won { "won" } else { "in_progress" }
    encode(RocJson.Object([
        { key: "app_id", value: RocJson.String("killer-sudoku") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "puzzle", value: RocJson.String(model.puzzle.to_str()) },
        { key: "cages", value: RocJson.Array(List.map(model.cages, |cage| RocJson.String(cage_text(model, cage)))) },
        { key: "givens", value: RocJson.Array(List.map(List.keep_if(all_cells, |c| is_given(model, c)), |c| RocJson.String(cell_name(c)))) },
        { key: "values", value: RocJson.String(Str.join_with(List.map(model.values, |v| v.to_str()), "")) },
        { key: "notes", value: RocJson.Array(List.map(model.notes, |m| RocJson.String(note_text(m)))) },
        { key: "selected", value: selected },
        { key: "filled", value: RocJson.Number(filled(model).to_str()) },
        { key: "conflicts", value: RocJson.Number(conflicts(model).to_str()) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "board", value: RocJson.String(Str.join_with(grid_lines(model), "\n")) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "history_length", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("killer-sudoku") },
            { key: "result_kind", value: RocJson.String("puzzle") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome) },
            { key: "summary", value: RocJson.String("${filled(model).to_str()} of 81 cells, ${model.moves.to_str()} moves") },
        ]) },
    ]))
}

## Canonical complete state: the seed and every accepted command, plus the
## hash, which must agree with a replay of the commands.
snapshot : Model -> Str
snapshot = |model| encode(RocJson.Object([
    { key: "version", value: RocJson.Number("1") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "history", value: RocJson.Array(List.map(model.history, |step| RocJson.String(step))) },
    { key: "hash", value: RocJson.String(hash(model).to_str()) },
]))

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        fields_valid = List.all(["version", "seed", "history", "hash"], |key| has_field(doc, key))
        numbers_valid = has_numeric_field(doc, "version") and has_numeric_field(doc, "seed")
        history = strings_field(doc, "history")
        replay = List.fold(history, { model: init(number_field(doc, "seed")), ok: Bool.True }, |acc, step| {
            next = update(acc.model, 0, step)
            { model: next, ok: acc.ok and next != acc.model }
        })
        rebuilt = replay.model
        valid = fields_valid and numbers_valid and has_array_field(doc, "history") and number_field(doc, "version") == 1 and replay.ok and rebuilt.history == history and hash(rebuilt).to_str() == string_field(doc, "hash")
        if valid { rebuilt } else { init(0) }
    }
    Err(_) => init(0)
}

# --- small helpers -------------------------------------------------------------------

xorshift : U64 -> U64
xorshift = |state| {
    s = if state == 0 { 88172645463325252 } else { state }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
lower_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }), "")

encode = |json| match RocJson.encode(json) { Ok(text) => text Err(_) => "{}" }
field = |json, key| match RocJson.get(json, key) { Ok(value) => value Err(_) => RocJson.Null }
has_field = |json, key| match RocJson.get(json, key) { Ok(_) => Bool.True Err(_) => Bool.False }
string_value = |json| match RocJson.as_string(json) { Ok(value) => value Err(_) => "" }
string_field = |json, key| string_value(field(json, key))
bool_field = |json, key| match RocJson.as_bool(field(json, key)) { Ok(value) => value Err(_) => Bool.False }
has_numeric_field = |json, key| match RocJson.as_number(field(json, key)) {
    Ok(text) => match U64.from_str(text) { Ok(_) => Bool.True Err(_) => Bool.False }
    Err(_) => Bool.False
}
has_array_field = |json, key| match RocJson.as_array(field(json, key)) { Ok(_) => Bool.True Err(_) => Bool.False }
number_value = |json| match RocJson.as_number(json) { Ok(text) => match U64.from_str(text) { Ok(n) => n Err(_) => 0 } Err(_) => 0 }
number_field = |json, key| number_value(field(json, key))
strings_field = |json, key| match RocJson.as_array(field(json, key)) { Ok(values) => List.map(values, string_value) Err(_) => [] }


# --- tests -------------------------------------------------------------------------

play : U64, List(Str) -> Model
play = |seed, commands| List.fold(commands, init(seed), |m, command| update(m, 0, command))

## Every empty cell of the hidden solution entered in reading order.
solve_commands : Model -> List(Str)
solve_commands = |model| List.map(List.keep_if(all_cells, |cell| !is_given(model, cell)), |cell| "${cell_name(cell)} ${(List.get(model.solution, cell) ?? 0).to_str()}")

digits : List(U8) -> Str
digits = |values| Str.join_with(List.map(values, |v| v.to_str()), "")

cage_targets : Model -> List(Str)
cage_targets = |model| List.map(model.cages, |cage| "${Str.join_with(List.map(cage.cells, cell_name), " ")}: ${cage.target.to_str()}")

given_names : Model -> List(Str)
given_names = |model| List.map(List.keep_if(all_cells, |c| is_given(model, c)), cell_name)


## List.set reports an index out of range; every index here is in range.
set_at : List(a), U64, a -> List(a)
set_at = |items, index, item| List.set(items, index, item) ?? items

expect {
    m = init(0)
    digits(m.solution) == "692475183574381692183296574358912467219764358467853219845139726726548931931627845" and given_names(m) == ["A6", "C9", "D2", "D3", "D6", "D7", "E5", "E8", "G3", "G9", "H2", "H4", "I2"] and List.len(m.cages) == 29 and List.take_first(cage_targets(m), 4) == ["A1 A2 A3: 17", "A4 B4: 7", "A5 B5 A6 A7: 21", "A8 A9: 11"] and hash(m) == 6903598777837395135
}

expect {
    m = init(7)
    digits(m.solution) == "382965741174382659965174823841623597759841236623759418536497182497218365218536974" and given_names(m) == ["A5", "B1", "C2", "C4", "C8", "C9", "D1", "D6", "F5", "H5", "I2", "I7", "I9"]
}

# Every seeded deal is a sudoku whose cages hold over it, cover all 81 cells
# with one to five cells each, and whose givens leave exactly one answer. A
# cage stays at one cell when every neighbour is taken or repeats its digit.
expect List.all([0, 1, 2, 42], |seed| {
    m = init(seed)
    made = { solution: m.solution, owner: m.owner, cages: m.cages, givens: m.givens }
    start = List.map_with_index(m.solution, |d, c| if is_given(m, c) { d } else { 0 })
    full = { ..m, values: m.solution }
    sizes = List.all(m.cages, |cage| List.len(cage.cells) >= 1 and List.len(cage.cells) <= 5)
    covered = List.fold(m.cages, 0, |n, cage| n + List.len(cage.cells)) == 81
    solved(full) and sizes and covered and solve(made, start) == [m.solution]
})

expect {
    m = play(0, solve_commands(init(0)))
    m.won and m.moves == 68 and m.message == "Solved in 68 moves." and hash(m) == 4738232906850731202 and update(m, 0, "a1 3") == m and update(m, 0, "undo") == m
}

expect {
    m = play(0, ["a1 6", "a2 6"])
    m.message == "A2 is 6, which repeats in its row, column, box or cage." and conflicts(m) == 2 and hash(m) == 16491084251508403937 and !m.won
}

expect {
    m = play(0, ["b3 5", "select a1", "4", "note c2 125", "note c2 1", "undo", "clear b3", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":7,\"y\":6}", "a6 1"])
    m.history == ["B3 5", "select A1", "A1 4", "note C2 125", "note C2 1", "undo", "B3 0", "select B2"] and m.message == "Selected B2." and hash(m) == 6416093498586466215 and cage_line(m) == "Cage of B2: 0 of 18, 0 of 3 cells filled"
}

expect {
    m = play(0, ["note c2 125"])
    (List.get(m.notes, 19) ?? 0) == 38 and m.message == "Pencil marks in C2: 125." and update(update(m, 0, "c2 4"), 0, "note c2 3") == update(m, 0, "c2 4")
}

expect {
    m = play(0, ["new"])
    m.puzzle == 8748534153485358512 and digits(m.solution) == "315678294492531687786249513648923175571864932239157846953716428167482359824395761" and given_names(m) == ["A4", "B1", "B2", "B5", "B8", "C9", "D1", "D3", "D4", "D8", "E6", "F3", "F5", "G3", "G5", "H5"] and List.len(m.cages) == 29 and hash(m) == 10797161802339014858 and m.history == ["new"] and update(m, 0, "reset") == init(0)
}

expect {
    rows = grid_lines(play(0, ["select b2"]))
    List.len(rows) == 29 and (List.get(rows, 0) ?? "") == "    1   2   3   4   5   6   7   8   9 " and (List.get(rows, 1) ?? "") == "  +===+===+===+===+===+===+===+===+===+" and (List.get(rows, 2) ?? "") == "  #17         #7  |21     :   |11     #" and (List.get(rows, 3) ?? "") == "A # .   .   . # . | .  (5): . | .   . #" and (List.get(rows, 4) ?? "") == "  +---+---+---+   +   +---+---+---+---+" and (List.get(rows, 10) ?? "") == "  +===+===+===+ . +===+===+===+===+ . +" and (List.get(rows, 28) ?? "") == "  +===+===+===+===+===+===+===+===+===+"
}

# Snapshots replay to the same grid and refuse tampering.
expect {
    m = play(3, ["a1 2", "note b2 36", "select c3", "5", "undo", "new", "d4 6"])
    text = snapshot(m)
    forged = encode(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("3") },
        { key: "history", value: RocJson.Array(List.map(m.history, |line| RocJson.String(line))) },
        { key: "hash", value: RocJson.String("1") },
    ]))
    m.history == ["A1 2", "note B2 36", "select C3", "undo", "new", "D4 6"] and hash(m) == 14902883175993527595 and restore(text) == m and restore(forged) == init(0) and restore("{}") == init(0)
}

# Rejected commands leave the model exactly as it was.
expect {
    m = init(0)
    List.all(["", "j1 2", "a0 2", "a1 10", "a1 0", "5", "clear a1", "a6 1", "note a6 1", "note a1 0", "note a1", "select z9", "undo", "reset", "fly", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":1,\"y\":3}"], |bad| update(m, 0, bad) == m)
}
