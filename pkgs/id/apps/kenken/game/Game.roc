import lib.RocJson
import lib.Pointer
import rng.Rng
import lib.RocList
import midway.HistorySave

# KenKen: a seeded 6x6 cage-arithmetic latin square. The seed shuffles the
# rows, columns and symbols of a cyclic latin square into a hidden solution,
# grows cages of one to four orthogonally connected cells over it and labels
# each cage with a target and an operation computed from that solution. The
# player wins when every row and column holds 1 to 6 once and every cage hits
# its target, whatever the hidden solution says.

Cage : { cells : List(U64), op : U8, target : U64 }

Undo : { cell : U64, value : U8, notes : U8 }

Command : [
    Reset,
    NewPuzzle,
    Set(U64, U8),
    SetSelected(U8),
    Note(U64, U8),
    Select(U64),
    UndoLast,
    Hint,
    NextPuzzle,
    Invalid,
]

Model : {
    seed : U64,
    puzzle : U64,
    solution : List(U8),
    owner : List(U8),
    cages : List(Cage),
    values : List(U8),
    notes : List(U8),
    selected : U64,
    undo : List(Undo),
    moves : U64,
    hints : U64,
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
no_cell = 36

all_cells : List(U64)
all_cells = List.map_with_index(List.repeat(0, 36), |_zero, i| i)

help_line : Str
help_line = "B3 5 places a digit, B3 0 or clear B3 empties a cell, note B3 125 toggles pencil marks, select B3 then 5, hint (-150), undo, next (after solving), new, reset"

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
        values: List.repeat(0, 36),
        notes: List.repeat(0, 36),
        selected: no_cell,
        undo: [],
        moves: 0,
        hints: 0,
        won: Bool.False,
        message: "Fill every row and column with 1 to 6 so each cage hits its target.",
        history: [],
    }
}

## A Fisher-Yates shuffle of 0..n-1 driven by xorshift.
shuffle : U64, U64 -> { order : List(U64), r : U64 }
shuffle = |n, start| {
    steps = List.map_with_index(List.repeat(0, n - 1), |_zero, k| n - 1 - k)
    List.fold(steps, { order: List.map_with_index(List.repeat(0, n), |_zero, i| i), r: start }, |acc, i| {
        r = Rng.step(acc.r)
        j = r % (i + 1)
        a = List.get(acc.order, i) ?? 0
        b = List.get(acc.order, j) ?? 0
        { order: RocList.replace_at(RocList.replace_at(acc.order, i, b), j, a), r: r }
    })
}

generate : U64 -> { solution : List(U8), owner : List(U8), cages : List(Cage) }
generate = |puzzle| {
    rows = shuffle(6, U64.bitwise_xor(puzzle, 15111065706836454659))
    cols = shuffle(6, rows.r)
    syms = shuffle(6, cols.r)
    solution = List.map_with_index(List.repeat(0, 36), |_zero, cell| {
        a = List.get(rows.order, cell / 6) ?? 0
        b = List.get(cols.order, cell % 6) ?? 0
        ((List.get(syms.order, (a + b) % 6) ?? 0) + 1).to_u8_wrap()
    })
    grown = List.fold(List.map_with_index(List.repeat(0, 36), |_zero, i| i), { owner: List.repeat(255, 36), groups: [], r: syms.r }, |acc, cell| {
        if (List.get(acc.owner, cell) ?? 0) != 255 {
            acc
        } else {
            r = Rng.step(acc.r)
            roll = r % 20
            size = if roll < 2 { 1 } else if roll < 11 { 2 } else if roll < 18 { 3 } else { 4 }
            id = List.len(acc.groups).to_u8_wrap()
            out = grow({ owner: RocList.replace_at(acc.owner, cell, id), cells: [cell], r: r }, size, id)
            { owner: out.owner, groups: List.append(acc.groups, out.cells), r: out.r }
        }
    })
    labelled = List.fold(grown.groups, { r: grown.r, out: [] }, |acc, cells| {
        values = List.map(cells, |c| (List.get(solution, c) ?? 0).to_u64())
        if List.len(cells) == 1 {
            { r: acc.r, out: List.append(acc.out, { cells: cells, op: 0, target: List.first(values) ?? 0 }) }
        } else {
            r = Rng.step(acc.r)
            cage =
                if List.len(cells) == 2 {
                    a = List.get(values, 0) ?? 1
                    b = List.get(values, 1) ?? 1
                    hi = if a > b { a } else { b }
                    lo = if a > b { b } else { a }
                    k = r % 4
                    if k == 0 and hi % lo == 0 {
                        { cells: cells, op: 4, target: hi / lo }
                    } else if k <= 1 {
                        { cells: cells, op: 2, target: hi - lo }
                    } else if k == 2 {
                        { cells: cells, op: 1, target: hi + lo }
                    } else {
                        { cells: cells, op: 3, target: hi * lo }
                    }
                } else if r % 2 == 0 {
                    { cells: cells, op: 1, target: List.fold(values, 0, |s, v| s + v) }
                } else {
                    { cells: cells, op: 3, target: List.fold(values, 1, |p, v| p * v) }
                }
            { r: r, out: List.append(acc.out, cage) }
        }
    })
    { solution: solution, owner: grown.owner, cages: labelled.out }
}

## Grows a cage one free neighbour at a time until it has size cells or no
## free neighbour is left.
grow : { owner : List(U8), cells : List(U64), r : U64 }, U64, U8 -> { owner : List(U8), cells : List(U64), r : U64 }
grow = |state, size, id| {
    if List.len(state.cells) >= size {
        state
    } else {
        candidates = List.fold(state.cells, [], |acc, m| {
            x = m % 6
            y = m / 6
            right = if x < 5 { [m + 1] } else { [] }
            down = if y < 5 { [m + 6] } else { [] }
            left = if x > 0 { [m - 1] } else { [] }
            up = if y > 0 { [m - 6] } else { [] }
            around = List.concat(List.concat(right, down), List.concat(left, up))
            List.fold(around, acc, |found, n| if (List.get(state.owner, n) ?? 0) == 255 and !List.contains(found, n) { List.append(found, n) } else { found })
        })
        if List.len(candidates) == 0 {
            state
        } else {
            r = Rng.step(state.r)
            pick = List.get(candidates, r % List.len(candidates)) ?? 0
            grow({ owner: RocList.replace_at(state.owner, pick, id), cells: List.append(state.cells, pick), r: r }, size, id)
        }
    }
}

op_symbol : U8 -> Str
op_symbol = |op|
    if op == 1 {
        "+"
    } else if op == 2 {
        "-"
    } else if op == 3 {
        "x"
    } else if op == 4 {
        "/"
    } else {
        ""
    }

cage_label : Cage -> Str
cage_label = |cage| "${cage.target.to_str()}${op_symbol(cage.op)}"

cage_holds : Cage, List(U8) -> Bool
cage_holds = |cage, values| {
    vals = List.map(cage.cells, |c| (List.get(values, c) ?? 0).to_u64())
    if List.any(vals, |v| v == 0) {
        Bool.False
    } else {
        hi = List.fold(vals, 0, |m, v| if v > m { v } else { m })
        lo = List.fold(vals, 9, |m, v| if v < m { v } else { m })
        if cage.op == 0 {
            hi == cage.target
        } else if cage.op == 1 {
            List.fold(vals, 0, |s, v| s + v) == cage.target
        } else if cage.op == 3 {
            List.fold(vals, 1, |p, v| p * v) == cage.target
        } else if cage.op == 2 {
            hi - lo == cage.target
        } else {
            lo * cage.target == hi
        }
    }
}

## A filled cell clashes when its digit appears again in its row or column.
clashes : List(U8), U64 -> Bool
clashes = |values, cell| {
    v = List.get(values, cell) ?? 0
    if v == 0 {
        Bool.False
    } else {
        List.any(List.map_with_index(values, |w, i| { w: w, i: i }), |e| e.i != cell and e.w == v and (e.i / 6 == cell / 6 or e.i % 6 == cell % 6))
    }
}

conflicts : List(U8) -> U64
conflicts = |values| List.len(List.keep_if(List.map_with_index(values, |_v, i| i), |i| clashes(values, i)))

filled : List(U8) -> U64
filled = |values| List.count_if(values, |v| v != 0)

solved : Model -> Bool
solved = |model| filled(model.values) == 36 and conflicts(model.values) == 0 and List.all(model.cages, |cage| cage_holds(cage, model.values))

## Live arcade score: 25 per filled cell, -50 per conflict cell, -150 per
## hint, +500 for solving. Signed, since penalties and hints can take it
## below zero. It is derived from the public grid and the hint count,
## never the solution.
score : Model -> I64
score = |model| {
    bonus = if model.won { 500.I64 } else { 0.I64 }
    filled(model.values).to_i64_wrap() * 25 - conflicts(model.values).to_i64_wrap() * 50 - model.hints.to_i64_wrap() * 150 + bonus
}

## Win grade by hints spent: S none, A up to 2, B up to 5, C beyond that.
grade : U64 -> Str
grade = |hints| if hints == 0 { "S" } else if hints <= 2 { "A" } else if hints <= 5 { "B" } else { "C" }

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
        fresh = puzzle_model(model.seed, Rng.step(model.puzzle))
        { ..fresh, message: "New puzzle." }
    }
    Set(cell, digit) => place(model, cell, digit)
    SetSelected(digit) => if model.selected == no_cell { model } else { place(model, model.selected, digit) }
    Note(cell, mask) => {
        current = List.get(model.notes, cell) ?? 0
        if model.won or (List.get(model.values, cell) ?? 0) != 0 or mask == 0 {
            model
        } else {
            entry = { cell: cell, value: 0, notes: current }
            { ..model, notes: RocList.replace_at(model.notes, cell, U8.bitwise_xor(current, mask)), undo: List.append(model.undo, entry), message: "Pencil marks in ${cell_name(cell)}: ${mask_digits(U8.bitwise_xor(current, mask))}." }
        }
    }
    Select(cell) => if cell == model.selected { model } else { { ..model, selected: cell, message: "Selected ${cell_name(cell)}." } }
    UndoLast =>
        if model.won {
            model
        } else {
            match List.last(model.undo) {
                Ok(entry) => {
                    values = RocList.replace_at(model.values, entry.cell, entry.value)
                    notes = RocList.replace_at(model.notes, entry.cell, entry.notes)
                    { ..model, values: values, notes: notes, undo: List.drop_last(model.undo, 1), message: "Undid the last change to ${cell_name(entry.cell)}." }
                }
                Err(_) => model
            }
        }
    Hint => hint(model)
    NextPuzzle =>
        if model.won {
            fresh = puzzle_model(model.seed, Rng.step(model.puzzle))
            { ..fresh, message: "Next puzzle." }
        } else {
            model
        }
    Invalid => model
}

## Fills the first cell that is empty or wrong with its solution digit,
## through the ordinary place path (so it counts a move, can be undone and
## can solve the puzzle), at a cost of 150 score. The hint count is spent
## up front, so a solving hint counts toward the grade, and undoing a hint
## does not refund it. Refused once the puzzle is solved.
hint : Model -> Model
hint = |model| {
    if model.won {
        model
    } else {
        cell = List.fold(all_cells, no_cell, |at, c| if at == no_cell and (List.get(model.values, c) ?? 0) != (List.get(model.solution, c) ?? 0) { c } else { at })
        if cell == no_cell {
            model
        } else {
            digit = List.get(model.solution, cell) ?? 0
            placed = place({ ..model, hints: model.hints + 1 }, cell, digit)
            if placed.won {
                placed
            } else {
                { ..placed, message: "Hint: ${cell_name(cell)} is ${digit.to_str()} (-150)." }
            }
        }
    }
}

## Writes a digit (or 0 to clear) into a cell, unless the puzzle is solved or
## the cell already holds it.
place : Model, U64, U8 -> Model
place = |model, cell, digit| {
    old = List.get(model.values, cell) ?? 0
    if model.won or old == digit {
        model
    } else {
        values = RocList.replace_at(model.values, cell, digit)
        entry = { cell: cell, value: old, notes: List.get(model.notes, cell) ?? 0 }
        placed = { ..model, values: values, undo: List.append(model.undo, entry), moves: model.moves + 1 }
        if solved(placed) {
            won_model = { ..placed, won: Bool.True }
            { ..won_model, message: "Solved in ${placed.moves.to_str()} moves. Grade ${grade(placed.hints)} · Score ${score(won_model).to_str()}." }
        } else if digit == 0 {
            { ..placed, message: "Cleared ${cell_name(cell)}." }
        } else if clashes(values, cell) {
            { ..placed, message: "${cell_name(cell)} is ${digit.to_str()}, which repeats in its row or column." }
        } else {
            { ..placed, message: "${cell_name(cell)} is ${digit.to_str()}." }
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
    Hint => "hint"
    NextPuzzle => "next"
    Invalid => ""
}

cell_name : U64 -> Str
cell_name = |cell| {
    letter = bytes_to_str([(cell / 6 + 65).to_u8_wrap()], "?")
    "${letter}${(cell % 6 + 1).to_str()}"
}

mask_digits : U8 -> Str
mask_digits = |mask| {
    digits = List.keep_if([1, 2, 3, 4, 5, 6], |d| U8.bitwise_and(mask, U8.shl_wrap(1, d)) != 0)
    if List.len(digits) == 0 { "none" } else { Str.join_with(List.map(digits, |d| d.to_str()), "") }
}

## A cell name such as b3: row letter a-f, then column 1-6.
parse_cell : Str -> U64
parse_cell = |word| {
    bytes = Str.to_utf8(word)
    letter = List.get(bytes, 0) ?? 0
    digit = List.get(bytes, 1) ?? 0
    if List.len(bytes) == 2 and letter >= 97 and letter <= 102 and digit >= 49 and digit <= 54 {
        (letter - 97).to_u64() * 6 + (digit - 49).to_u64()
    } else {
        no_cell
    }
}

## A single digit 0-6, or 7 when the word is anything else.
parse_digit : Str -> U8
parse_digit = |word| {
    bytes = Str.to_utf8(word)
    d = List.get(bytes, 0) ?? 0
    if List.len(bytes) == 1 and d >= 48 and d <= 54 { d - 48 } else { 7 }
}

## Pencil digits 1-6 as a bit mask (bit d for digit d), or 0 when any
## character is not such a digit.
parse_mask : Str -> U8
parse_mask = |word| {
    bytes = Str.to_utf8(word)
    good = List.len(bytes) >= 1 and List.len(bytes) <= 6 and List.all(bytes, |b| b >= 49 and b <= 54)
    if good { List.fold(bytes, 0, |m, b| U8.bitwise_or(m, U8.shl_wrap(1, b - 48))) } else { 0 }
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
        } else if text == "hint" {
            Hint
        } else if text == "next" {
            NextPuzzle
        } else if count == 1 and parse_digit(first) <= 6 {
            SetSelected(parse_digit(first))
        } else if count == 2 and parse_cell(first) != no_cell and parse_digit(second) <= 6 {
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
        tap = Pointer.read(doc)
        valid = tap.release and tap.button == "primary" and tap.is_click
        x = tap.x
        y = tap.y
        if valid and x >= 2 and y >= 3 and (x - 2) / 7 < 6 and (y - 3) / 3 < 6 {
            Select(((y - 3) / 3) * 6 + (x - 2) / 7)
        } else {
            Invalid
        }
    }
    Err(_) => Invalid
}

# --- views and records ---------------------------------------------------------------

owner_at : Model, U64 -> U8
owner_at = |model, cell| List.get(model.owner, cell) ?? 0

## The label shown in the first cell of each cage, blank elsewhere.
label_at : Model, U64 -> Str
label_at = |model, cell| {
    cage = List.get(model.cages, (owner_at(model, cell)).to_u64()) ?? { cells: [], op: 0, target: 0 }
    first = List.first(cage.cells) ?? no_cell
    if first == cell { cage_label(cage) } else { "" }
}

pad : Str, U64 -> Str
pad = |text, width| {
    n = Str.count_utf8_bytes(text)
    if n >= width { text } else { "${text}${Str.join_with(List.repeat(" ", width - n), "")}" }
}

border : Model, U64 -> Str
border = |model, row| {
    parts = List.map_with_index(List.repeat(0, 6), |_zero, col| {
        cell = row * 6 + col
        open = row > 0 and row < 6 and owner_at(model, cell) == owner_at(model, cell - 6)
        if open { "+      " } else { "+------" }
    })
    "  ${Str.join_with(parts, "")}+"
}

wall : Model, U64 -> Str
wall = |model, cell| if cell % 6 > 0 and owner_at(model, cell) == owner_at(model, cell - 1) { " " } else { "|" }

value_text : Model, U64 -> Str
value_text = |model, cell| {
    v = List.get(model.values, cell) ?? 0
    shown = if v == 0 { "." } else { v.to_str() }
    marks = List.get(model.notes, cell) ?? 0
    if cell == model.selected {
        " [${shown}]  "
    } else if v == 0 and marks != 0 {
        pad(mask_digits(marks), 6)
    } else {
        "  ${shown}   "
    }
}

grid_lines : Model -> List(Str)
grid_lines = |model| {
    header = "  ${Str.join_with(List.map_with_index(List.repeat(0, 6), |_zero, col| "   ${(col + 1).to_str()}   "), "")}"
    rows = List.join_map(List.map_with_index(List.repeat(0, 6), |_zero, row| row), |row| {
        cells = List.map_with_index(List.repeat(0, 6), |_zero, col| row * 6 + col)
        labels = Str.join_with(List.map(cells, |cell| "${wall(model, cell)}${pad(label_at(model, cell), 6)}"), "")
        values = Str.join_with(List.map(cells, |cell| "${wall(model, cell)}${value_text(model, cell)}"), "")
        letter = bytes_to_str([(row + 65).to_u8_wrap()], "?")
        [border(model, row), "  ${labels}|", "${letter} ${values}|"]
    })
    List.concat(List.concat([header], rows), [border(model, 6)])
}

view : Model -> Str
view = |model| {
    state = if model.won { "solved" } else { "playing" }
    title = "KENKEN 6x6  seed=${model.seed.to_str()}  puzzle ${model.puzzle.to_str()}  ${state}"
    status = "Filled ${filled(model.values).to_str()}/36 · Conflicts ${conflicts(model.values).to_str()} · Moves ${model.moves.to_str()} · Score ${score(model).to_str()} · Hints ${model.hints.to_str()}"
    "${title}\n${Str.join_with(grid_lines(model), "\n")}\n${status}\n${model.message}\n[Hint] [Undo] [Next] [Reset]\n${help_line}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

note_text : U8 -> Str
note_text = |marks| if marks == 0 { "" } else { mask_digits(marks) }

## A deterministic digest of the puzzle and the player's grid.
hash : Model -> U64
hash = |model| {
    won_flag = if model.won { 1 } else { 0 }
    words = List.concat(List.concat(model.values, model.notes), [model.selected.to_u8_wrap(), won_flag])
    List.fold(words, Rng.step(U64.bitwise_xor(model.puzzle, 6364136223846793005)), |h, w| Rng.step(U64.bitwise_xor(h, w.to_u64())))
}

## Public records hold the cages and the player's grid, never the solution.
records : Model -> Str
records = |model| {
    selected = if model.selected == no_cell { RocJson.Null } else { RocJson.String(cell_name(model.selected)) }
    outcome = if model.won { "won" } else { "in_progress" }
    RocJson.encode_or(RocJson.Object([
        { key: "app_id", value: RocJson.String("kenken") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "puzzle", value: RocJson.String(model.puzzle.to_str()) },
        { key: "cages", value: RocJson.Array(List.map(model.cages, |cage| RocJson.String("${Str.join_with(List.map(cage.cells, cell_name), " ")}: ${cage_label(cage)}"))) },
        { key: "values", value: RocJson.String(Str.join_with(List.map(model.values, |v| v.to_str()), "")) },
        { key: "notes", value: RocJson.Array(List.map(model.notes, |m| RocJson.String(note_text(m)))) },
        { key: "selected", value: selected },
        { key: "filled", value: RocJson.Number(filled(model.values).to_str()) },
        { key: "conflicts", value: RocJson.Number(conflicts(model.values).to_str()) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "grade", value: if model.won { RocJson.String(grade(model.hints)) } else { RocJson.Null } },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "board", value: RocJson.String(Str.join_with(grid_lines(model), "\n")) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "history_length", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("kenken") },
            { key: "result_kind", value: RocJson.String("puzzle") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome) },
            { key: "summary", value: RocJson.String("${filled(model.values).to_str()} of 36 cells, ${model.moves.to_str()} moves") },
        ]) },
    ]), "{}")
}

## Canonical complete state: the seed and every accepted command, plus the
## hash, which must agree with a replay of the commands.
snapshot : Model -> Str
snapshot = |model| HistorySave.write(model.seed, model.history, hash(model))

restore : Str -> Model
restore = |text| HistorySave.restore(text, init, |m, line| update(m, 0, line), |m| m.history, hash)

# --- small helpers -------------------------------------------------------------------

bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
lower_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }), "")


# --- tests -------------------------------------------------------------------------

play : U64, List(Str) -> Model
play = |seed, commands| List.fold(commands, init(seed), |m, command| update(m, 0, command))

## Every cell of the hidden solution entered in reading order.
solve_commands : Model -> List(Str)
solve_commands = |model| List.map_with_index(model.solution, |d, cell| "${cell_name(cell)} ${d.to_str()}")

digits : List(U8) -> Str
digits = |values| Str.join_with(List.map(values, |v| v.to_str()), "")

cage_texts : Model -> List(Str)
cage_texts = |model| List.map(model.cages, |cage| "${Str.join_with(List.map(cage.cells, cell_name), " ")}: ${cage_label(cage)}")

## List.set reports an index out of range; every index here is in range.

expect digits(init(0).solution) == "546132365421614253253614421365132546"
expect digits(init(7).solution) == "451263234156325641162435613524546312"

expect cage_texts(init(0)) == ["A1: 5", "A2 A3: 10+", "A4: 1", "A5 A6 B5 C5: 60x", "B1: 3", "B2 B3 C2: 30x", "B4 C4: 2/", "B6 C6: 3/", "C1 D1 E1: 48x", "C3 D3 E3 D2: 13+", "D4 E4: 3-", "D5 E5 F5 E6: 16+", "D6: 4", "E2 F2 F3: 12x", "F1: 1", "F4: 5", "F6: 6"]
expect List.take_first(cage_texts(init(7)), 3) == ["A1: 4", "A2 A3 A4: 10x", "A5 B5 A6: 14+"]

# Every seeded solution is a latin square, every cage holds over it, and the
# cages cover all 36 cells once with connected groups of one to four.
expect List.all(List.map_with_index(List.repeat(0, 40), |_zero, i| init(i * 7919)), |m| {
    latin = conflicts(m.solution) == 0 and List.all(m.solution, |d| d >= 1 and d <= 6)
    holds = List.all(m.cages, |cage| cage_holds(cage, m.solution))
    sizes = List.all(m.cages, |cage| List.len(cage.cells) >= 1 and List.len(cage.cells) <= 4)
    covered = List.fold(m.cages, 0, |n, cage| n + List.len(cage.cells)) == 36
    latin and holds and sizes and covered
})

expect hash(init(0)) == 16167939144853318789

expect {
    m = play(0, solve_commands(init(0)))
    m.won and m.moves == 36 and m.hints == 0 and score(m) == 1400 and m.message == "Solved in 36 moves. Grade S · Score 1400." and hash(m) == 7812988116295317010 and update(m, 0, "a1 3") == m and update(m, 0, "undo") == m
}

expect {
    m = play(0, ["a1 5", "a2 5"])
    m.message == "A2 is 5, which repeats in its row or column." and conflicts(m.values) == 2 and score(m) == -50 and hash(m) == 1946966753760948077 and !m.won
}

expect {
    m = play(0, ["b3 5", "select a1", "4", "note c2 125", "note c2 1", "undo", "clear b3", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":10,\"y\":7}"])
    m.history == ["B3 5", "select A1", "A1 4", "note C2 125", "note C2 1", "undo", "B3 0", "select B2"] and m.message == "Selected B2." and hash(m) == 6703238503154971922
}

expect {
    m = play(0, ["note c2 125"])
    (List.get(m.notes, 13) ?? 0) == 38 and m.message == "Pencil marks in C2: 125." and update(update(m, 0, "c2 4"), 0, "note c2 3") == update(m, 0, "c2 4")
}

expect {
    m = play(0, ["new"])
    m.puzzle == 8748534153485358512 and digits(m.solution) == "136452254631561243342165415326623514" and List.len(m.cages) == 16 and hash(m) == 8028114493970917080 and m.history == ["new"] and update(m, 0, "reset") == init(0)
}

expect {
    m = play(0, ["select b2"])
    rows = grid_lines(m)
    List.len(rows) == 20 and (List.get(rows, 0) ?? "") == "     1      2      3      4      5      6   " and (List.get(rows, 2) ?? "") == "  |5     |10+          |1     |60x          |" and (List.get(rows, 6) ?? "") == "B |  .   | [.]     .   |  .   |  .   |  .   |" and (List.get(rows, 7) ?? "") == "  +------+      +------+      +      +      +"
}

# Snapshots replay to the same grid and refuse tampering.
expect {
    m = play(3, ["a1 2", "note b2 36", "select c3", "5", "undo", "new", "d4 6"])
    text = snapshot(m)
    forged = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("3") },
        { key: "history", value: RocJson.from_strings(m.history) },
        { key: "hash", value: RocJson.String("1") },
    ]), "{}")
    restore(text) == m and restore(forged) == init(0) and restore("{}") == init(0)
}

# Rejected commands leave the model exactly as it was.
expect {
    m = init(4)
    List.all(["", "g1 2", "a7 2", "a1 7", "a1 0", "5", "clear a1", "note a1 7", "note a1 0", "note a1", "select z9", "undo", "reset", "next", "fly", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":1,\"y\":3}"], |bad| update(m, 0, bad) == m)
}

# A hint fills the first empty-or-wrong cell with its solution digit and
# costs 150: seed 0 opens 5, so one hint scores 25 - 150.
expect {
    m = play(0, ["hint"])
    digits(m.values) == "500000000000000000000000000000000000" and m.hints == 1 and m.moves == 1 and score(m) == -125 and m.message == "Hint: A1 is 5 (-150)." and m.history == ["hint"]
}
expect {
    m = play(0, ["a1 1", "hint"])
    digits(m.values) == "500000000000000000000000000000000000" and m.hints == 1 and score(m) == -125 and m.message == "Hint: A1 is 5 (-150)."
}

# Undoing a hint restores the cell but does not refund the hint.
expect {
    m = play(0, ["hint", "undo"])
    digits(m.values) == "000000000000000000000000000000000000" and m.hints == 1 and score(m) == -150
}

# Hinting every cell solves the puzzle at grade C, and hints then refuse.
expect {
    m = play(0, List.repeat("hint", 36))
    m.won and m.hints == 36 and m.moves == 36 and score(m) == -4000 and m.message == "Solved in 36 moves. Grade C · Score -4000." and update(m, 0, "hint") == m
}
expect grade(0) == "S" and grade(1) == "A" and grade(2) == "A" and grade(3) == "B" and grade(5) == "B" and grade(6) == "C"

# Next is refused before a win and deals the following puzzle after one.
expect update(init(0), 0, "next") == init(0)
expect {
    won = play(0, solve_commands(init(0)))
    m = update(won, 0, "next")
    !m.won and m.puzzle == 8748534153485358512 and m.hints == 0 and m.moves == 0 and m.message == "Next puzzle." and List.last(m.history) == Ok("next") and m.puzzle == play(0, ["new"]).puzzle
}

# Snapshots replay hint and next exactly: hint to a win, deal the next
# puzzle, hint there, and the whole history restores to the same model.
expect {
    m = play(0, List.concat(List.repeat("hint", 36), ["next", "hint"]))
    restore(snapshot(m)) == m and List.len(m.history) == 38 and List.get(m.history, 36) == Ok("next") and List.last(m.history) == Ok("hint") and m.hints == 1 and score(m) == -125 and m.message == "Hint: A1 is 1 (-150)."
}

# The score and hint count are recorded and shown, with the button row,
# without the solution.
expect {
    m = play(0, ["hint"])
    Str.contains(records(m), "\"score\":-125") and Str.contains(records(m), "\"hints\":1") and Str.contains(records(m), "\"grade\":null") and Str.contains(view(m), "[Hint] [Undo] [Next] [Reset]") and Str.contains(view(m), "Filled 1/36 · Conflicts 0 · Moves 1 · Score -125 · Hints 1")
}
