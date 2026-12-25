import lib.RocJson
import lib.Pointer
import rng.Rng
import lib.RocList
import midway.HistorySave

# Skyscrapers: a seeded 5x5 latin square of tower heights. The seed shuffles
# the rows, columns and heights of a cyclic latin square into a hidden
# solution, and each edge clue counts the towers seen from that edge, where a
# tower hides every shorter tower behind it. A solver counts the answers the
# clues allow and gives one more cell wherever a second answer differs, so every
# deal has exactly one answer. The player wins when every row and column holds
# 1 to 5 once and every clue counts right, whatever the hidden solution says.

Clues : { top : List(U64), bottom : List(U64), left : List(U64), right : List(U64) }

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
    clues : Clues,
    givens : List(Bool),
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
no_cell = 25

all_cells : List(U64)
all_cells = List.map_with_index(List.repeat(0, 25), |_zero, i| i)

lanes : List(U64)
lanes = [0, 1, 2, 3, 4]

heights : List(U8)
heights = [1, 2, 3, 4, 5]

help_line : Str
help_line = "B3 5 places a height, B3 0 or clear B3 empties a cell, note B3 125 toggles pencil marks, select B3 then 5, hint (-150), undo, next (after solving), new, reset"

intro : Str
intro = "Place heights 1 to 5 once in every row and column so each edge clue counts the towers seen from it."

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
        clues: made.clues,
        givens: made.givens,
        values: List.map_with_index(made.solution, |d, c| if List.get(made.givens, c) ?? Bool.False { d } else { 0 }),
        notes: List.repeat(0, 25),
        selected: no_cell,
        undo: [],
        moves: 0,
        hints: 0,
        won: Bool.False,
        message: intro,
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

generate : U64 -> { solution : List(U8), clues : Clues, givens : List(Bool) }
generate = |puzzle| {
    rows = shuffle(5, U64.bitwise_xor(puzzle, 11400714819323198485))
    cols = shuffle(5, rows.r)
    syms = shuffle(5, cols.r)
    solution = List.map(all_cells, |cell| {
        a = List.get(rows.order, cell / 5) ?? 0
        b = List.get(cols.order, cell % 5) ?? 0
        ((List.get(syms.order, (a + b) % 5) ?? 0) + 1).to_u8_wrap()
    })
    clues = clues_of(solution)
    { solution: solution, clues: clues, givens: settle(solution, clues, List.repeat(Bool.False, 25), 0) }
}

## Gives one more cell wherever a second answer differs from the solution,
## until the clues and givens allow only one answer.
settle : List(U8), Clues, List(Bool), U64 -> List(Bool)
settle = |solution, clues, givens, round| {
    start = List.map_with_index(solution, |d, c| if List.get(givens, c) ?? Bool.False { d } else { 0 })
    found = solve(clues, start)
    if round >= 25 or List.len(found) < 2 {
        givens
    } else {
        first = List.get(found, 0) ?? []
        other = if first == solution { List.get(found, 1) ?? [] } else { first }
        differs = List.fold(all_cells, no_cell, |at, c| if at == no_cell and (List.get(other, c) ?? 0) != (List.get(solution, c) ?? 0) { c } else { at })
        settle(solution, clues, RocList.replace_at(givens, differs, Bool.True), round + 1)
    }
}

## Towers seen along a line of heights: each one taller than all before it.
## The same items in the opposite order.
reversed : List(U8) -> List(U8)
reversed = |items| List.fold(items, [], |acc, item| List.prepend(acc, item))

seen : List(U8) -> U64
seen = |line| {
    out = List.fold(line, { tallest: 0, count: 0 }, |acc, h| {
        taller = { tallest: h, count: acc.count + 1 }
        if h > acc.tallest { taller } else { acc }
    })
    out.count
}

tallest : List(U8) -> U8
tallest = |line| List.fold(line, 0, |m, h| if h > m { h } else { m })

row_of : List(U8), U64 -> List(U8)
row_of = |values, y| List.sublist(values, { start: y * 5, len: 5 })

col_of : List(U8), U64 -> List(U8)
col_of = |values, x| List.map(lanes, |y| List.get(values, y * 5 + x) ?? 0)

clue_at : List(U64), U64 -> U64
clue_at = |line, i| List.get(line, i) ?? 0

clues_of : List(U8) -> Clues
clues_of = |solution| {
    top: List.map(lanes, |i| seen(col_of(solution, i))),
    bottom: List.map(lanes, |i| seen(reversed(col_of(solution, i)))),
    left: List.map(lanes, |i| seen(row_of(solution, i))),
    right: List.map(lanes, |i| seen(reversed(row_of(solution, i)))),
}

# --- the solver --------------------------------------------------------------------

## Up to two complete answers, filling cells in reading order.
solve : Clues, List(U8) -> List(List(U8))
solve = |clues, start| search(clues, start, List.repeat(0, 25), 0, [])

search : Clues, List(U8), List(U8), U64, List(List(U8)) -> List(List(U8))
search = |clues, start, vals, c, found| {
    if List.len(found) >= 2 {
        found
    } else if c == 25 {
        List.append(found, vals)
    } else {
        given = List.get(start, c) ?? 0
        List.fold(heights, found, |f, d| {
            if List.len(f) >= 2 or (given != 0 and given != d) or !fits(clues, vals, c, d) {
                f
            } else {
                search(clues, start, RocList.replace_at(vals, c, d), c + 1, f)
            }
        })
    }
}

## A line read from its clue's edge so far: it never shows more towers than
## the clue, and once the tallest tower stands it shows exactly the clue.
prefix_ok : List(U8), U64 -> Bool
prefix_ok = |line, clue| {
    n = seen(line)
    n <= clue and (tallest(line) < 5 or n == clue)
}

## Whether height d can go in cell c with the earlier cells filled: no repeat
## in its row or column, within reach of every edge clue (a tower d cells high
## with a clue of k at its edge stands at most 6 - k plus its distance from
## that edge), and every line so far consistent with its clues.
fits : Clues, List(U8), U64, U8 -> Bool
fits = |clues, vals, c, d| {
    y = c / 5
    x = c % 5
    dv = d.to_u64()
    l = clue_at(clues.left, y)
    r = clue_at(clues.right, y)
    t = clue_at(clues.top, x)
    b = clue_at(clues.bottom, x)
    bounded = dv + l <= 6 + x and dv + r <= 10 - x and dv + t <= 6 + y and dv + b <= 10 - y
    if !bounded {
        Bool.False
    } else {
        row_before = List.sublist(vals, { start: y * 5, len: x })
        col_before = List.map(List.take_first(lanes, y), |k| List.get(vals, k * 5 + x) ?? 0)
        if List.contains(row_before, d) or List.contains(col_before, d) {
            Bool.False
        } else {
            row = List.append(row_before, d)
            col = List.append(col_before, d)
            right_ok = x != 4 or seen(reversed(row)) == r
            bottom_ok = y != 4 or seen(reversed(col)) == b
            prefix_ok(row, l) and prefix_ok(col, t) and right_ok and bottom_ok
        }
    }
}

# --- rules ---------------------------------------------------------------------------

## A filled cell clashes when its height appears again in its row or column.
clashes : List(U8), U64 -> Bool
clashes = |values, cell| {
    v = List.get(values, cell) ?? 0
    if v == 0 {
        Bool.False
    } else {
        List.any(List.map_with_index(values, |w, i| { w: w, i: i }), |e| e.i != cell and e.w == v and (e.i / 5 == cell / 5 or e.i % 5 == cell % 5))
    }
}

conflicts : List(U8) -> U64
conflicts = |values| List.count_if(all_cells, |i| clashes(values, i))

filled : List(U8) -> U64
filled = |values| List.count_if(values, |v| v != 0)

ClueLine : { clue : U64, line : List(U8) }

## Every clue with the heights read from its edge.
clue_lines : Model -> List(ClueLine)
clue_lines = |model| List.join(List.map(lanes, |i| {
    col = col_of(model.values, i)
    row = row_of(model.values, i)
    from_top = { clue: clue_at(model.clues.top, i), line: col }
    from_bottom = { clue: clue_at(model.clues.bottom, i), line: reversed(col) }
    from_left = { clue: clue_at(model.clues.left, i), line: row }
    from_right = { clue: clue_at(model.clues.right, i), line: reversed(row) }
    [from_top, from_bottom, from_left, from_right]
}))

## Clues whose line is full but shows a different number of towers.
clues_off : Model -> U64
clues_off = |model| List.count_if(clue_lines(model), |entry| List.all(entry.line, |h| h != 0) and seen(entry.line) != entry.clue)

solved : Model -> Bool
solved = |model| filled(model.values) == 25 and conflicts(model.values) == 0 and clues_off(model) == 0

is_given : Model, U64 -> Bool
is_given = |model, cell| List.get(model.givens, cell) ?? Bool.False

## Live arcade score: 25 per filled non-given cell, -50 per conflict cell,
## -25 per full clue line that counts wrong, -150 per hint, +500 for solving.
## Signed, since penalties and hints can take it below zero. It is derived
## from the public grid, the clues and the hint count, never the solution.
score : Model -> I64
score = |model| {
    open_filled = List.count_if(all_cells, |c| !is_given(model, c) and (List.get(model.values, c) ?? 0) != 0)
    bonus = if model.won { 500.I64 } else { 0.I64 }
    open_filled.to_i64_wrap() * 25 - conflicts(model.values).to_i64_wrap() * 50 - clues_off(model).to_i64_wrap() * 25 - model.hints.to_i64_wrap() * 150 + bonus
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

## Fills the first non-given cell that is empty or wrong with its solution
## height, through the ordinary place path (so it counts a move, can be
## undone and can solve the puzzle), at a cost of 150 score. The hint count
## is spent up front, so a solving hint counts toward the grade, and undoing
## a hint does not refund it. Refused once the puzzle is solved.
hint : Model -> Model
hint = |model| {
    if model.won {
        model
    } else {
        cell = List.fold(all_cells, no_cell, |at, c| if at == no_cell and !is_given(model, c) and (List.get(model.values, c) ?? 0) != (List.get(model.solution, c) ?? 0) { c } else { at })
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

## Writes a height (or 0 to clear) into a cell, unless the puzzle is solved,
## the cell is given or it already holds that height.
place : Model, U64, U8 -> Model
place = |model, cell, digit| {
    old = List.get(model.values, cell) ?? 0
    if model.won or is_given(model, cell) or old == digit {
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
    letter = bytes_to_str([(cell / 5 + 65).to_u8_wrap()], "?")
    "${letter}${(cell % 5 + 1).to_str()}"
}

mask_digits : U8 -> Str
mask_digits = |mask| {
    marked = List.keep_if(heights, |d| U8.bitwise_and(mask, U8.shl_wrap(1, d)) != 0)
    if List.len(marked) == 0 { "none" } else { Str.join_with(List.map(marked, |d| d.to_str()), "") }
}

## A cell name such as b3: row letter a-e, then column 1-5.
parse_cell : Str -> U64
parse_cell = |word| {
    bytes = Str.to_utf8(word)
    letter = List.get(bytes, 0) ?? 0
    digit = List.get(bytes, 1) ?? 0
    if List.len(bytes) == 2 and letter >= 97 and letter <= 101 and digit >= 49 and digit <= 53 {
        (letter - 97).to_u64() * 5 + (digit - 49).to_u64()
    } else {
        no_cell
    }
}

## A single height 0-5, or 6 when the word is anything else.
parse_digit : Str -> U8
parse_digit = |word| {
    bytes = Str.to_utf8(word)
    d = List.get(bytes, 0) ?? 0
    if List.len(bytes) == 1 and d >= 48 and d <= 53 { d - 48 } else { 6 }
}

## Pencil heights 1-5 as a bit mask (bit d for height d), or 0 when any
## character is not such a height.
parse_mask : Str -> U8
parse_mask = |word| {
    bytes = Str.to_utf8(word)
    good = List.len(bytes) >= 1 and List.len(bytes) <= 5 and List.all(bytes, |b| b >= 49 and b <= 53)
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
        } else if count == 1 and parse_digit(first) <= 5 {
            SetSelected(parse_digit(first))
        } else if count == 2 and parse_cell(first) != no_cell and parse_digit(second) <= 5 {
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
        if valid and x >= 6 and x <= 20 and y >= 4 and y <= 8 {
            Select((y - 4) * 5 + (x - 6) / 3)
        } else {
            Invalid
        }
    }
    Err(_) => Invalid
}

# --- views and records ---------------------------------------------------------------

## Given cells show in parentheses, the selected cell in brackets, and an
## empty cell with pencil marks as *.
cell_text : Model, U64 -> Str
cell_text = |model, cell| {
    v = List.get(model.values, cell) ?? 0
    marks = List.get(model.notes, cell) ?? 0
    shown = if v != 0 { v.to_str() } else if marks != 0 { "*" } else { "." }
    if cell == model.selected {
        "[${shown}]"
    } else if is_given(model, cell) {
        "(${shown})"
    } else {
        " ${shown} "
    }
}

edge_line : List(U64) -> Str
edge_line = |numbers| "       ${Str.join_with(List.map(numbers, |n| n.to_str()), "  ")}"

border_line : Str
border_line = "     +---------------+"

grid_lines : Model -> List(Str)
grid_lines = |model| {
    rows = List.map(lanes, |y| {
        letter = bytes_to_str([(y + 65).to_u8_wrap()], "?")
        cells = Str.join_with(List.map(lanes, |x| cell_text(model, y * 5 + x)), "")
        "${letter}  ${clue_at(model.clues.left, y).to_str()} |${cells}| ${clue_at(model.clues.right, y).to_str()}"
    })
    List.join([[edge_line([1, 2, 3, 4, 5]), edge_line(model.clues.top), border_line], rows, [border_line, edge_line(model.clues.bottom)]])
}

status_line : Model -> Str
status_line = |model| "Filled ${filled(model.values).to_str()}/25 · Conflicts ${conflicts(model.values).to_str()} · Clues off ${clues_off(model).to_str()} · Moves ${model.moves.to_str()} · Score ${score(model).to_str()} · Hints ${model.hints.to_str()}"

view : Model -> Str
view = |model| {
    state = if model.won { "solved" } else { "playing" }
    title = "SKYSCRAPERS 5x5  seed=${model.seed.to_str()}  puzzle ${model.puzzle.to_str()}  ${state}"
    "${title}\n${Str.join_with(grid_lines(model), "\n")}\n${status_line(model)}\n${model.message}\n[Hint] [Undo] [Next] [Reset]\n${help_line}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

note_text : U8 -> Str
note_text = |marks| if marks == 0 { "" } else { mask_digits(marks) }

clue_text : List(U64) -> Str
clue_text = |line| Str.join_with(List.map(line, |n| n.to_str()), "")

## A deterministic digest of the puzzle and the player's grid.
hash : Model -> U64
hash = |model| {
    won_flag = if model.won { 1 } else { 0 }
    words = List.concat(List.concat(model.values, model.notes), [model.selected.to_u8_wrap(), won_flag])
    List.fold(words, Rng.step(U64.bitwise_xor(model.puzzle, 7046029254386353131)), |h, w| Rng.step(U64.bitwise_xor(h, w.to_u64())))
}

## Public records hold the clues, the givens and the player's grid, never the
## solution.
records : Model -> Str
records = |model| {
    selected = if model.selected == no_cell { RocJson.Null } else { RocJson.String(cell_name(model.selected)) }
    outcome = if model.won { "won" } else { "in_progress" }
    given_cells = List.keep_if(all_cells, |c| is_given(model, c))
    RocJson.encode_or(RocJson.Object([
        { key: "app_id", value: RocJson.String("skyscrapers-puzzle") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "puzzle", value: RocJson.String(model.puzzle.to_str()) },
        { key: "top", value: RocJson.String(clue_text(model.clues.top)) },
        { key: "bottom", value: RocJson.String(clue_text(model.clues.bottom)) },
        { key: "left", value: RocJson.String(clue_text(model.clues.left)) },
        { key: "right", value: RocJson.String(clue_text(model.clues.right)) },
        { key: "givens", value: RocJson.Array(List.map(given_cells, |c| RocJson.String(cell_name(c)))) },
        { key: "values", value: RocJson.String(Str.join_with(List.map(model.values, |v| v.to_str()), "")) },
        { key: "notes", value: RocJson.Array(List.map(model.notes, |m| RocJson.String(note_text(m)))) },
        { key: "selected", value: selected },
        { key: "filled", value: RocJson.Number(filled(model.values).to_str()) },
        { key: "conflicts", value: RocJson.Number(conflicts(model.values).to_str()) },
        { key: "clues_off", value: RocJson.Number(clues_off(model).to_str()) },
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
            { key: "app_id", value: RocJson.String("skyscrapers-puzzle") },
            { key: "result_kind", value: RocJson.String("puzzle") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome) },
            { key: "summary", value: RocJson.String("${filled(model.values).to_str()} of 25 cells, ${model.moves.to_str()} moves") },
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

## Every open cell of the hidden solution entered in reading order.
solve_commands : Model -> List(Str)
solve_commands = |model| List.map(List.keep_if(all_cells, |c| !is_given(model, c)), |c| "${cell_name(c)} ${(List.get(model.solution, c) ?? 0).to_str()}")

digits : List(U8) -> Str
digits = |values| Str.join_with(List.map(values, |v| v.to_str()), "")

## List.set reports an index out of range; every index here is in range.

expect digits(init(0).solution) == "5412315234213453245143512" and clue_text(init(0).clues.top) == "12543" and clue_text(init(0).clues.bottom) == "22122" and clue_text(init(0).clues.left) == "12432" and clue_text(init(0).clues.right) == "32122"
expect digits(init(7).solution) == "3415253421125432531441235" and List.all(init(7).givens, |g| !g)

# Seed 6's clues alone allow two answers, so A2 is given.
expect {
    m = init(6)
    digits(m.solution) == "4213514352532413152425413" and List.keep_if(all_cells, |c| is_given(m, c)) == [1] and digits(m.values) == "0200000000000000000000000"
}
expect List.keep_if(all_cells, |c| is_given(init(34), c)) == [0, 6]

expect seen([2, 1, 5, 3, 4]) == 2 and seen([1, 2, 3, 4, 5]) == 5 and seen([5, 4, 3, 2, 1]) == 1

# Every seeded deal is a latin square whose clues hold over it, and the clues
# with its givens allow exactly one answer.
expect List.all([0, 1, 6, 34, 42, 2026], |seed| {
    m = init(seed)
    latin = conflicts(m.solution) == 0 and List.all(m.solution, |d| d >= 1 and d <= 5)
    full = { ..m, values: m.solution }
    start = List.map_with_index(m.solution, |d, c| if is_given(m, c) { d } else { 0 })
    latin and clues_off(full) == 0 and solve(m.clues, start) == [m.solution]
})

expect hash(init(0)) == 18064998346206809107

expect {
    m = play(0, solve_commands(init(0)))
    m.won and m.moves == 25 and m.hints == 0 and score(m) == 1125 and m.message == "Solved in 25 moves. Grade S · Score 1125." and hash(m) == 10970148869497685282 and update(m, 0, "a1 3") == m and update(m, 0, "undo") == m
}

expect {
    m = play(0, ["a1 5", "a2 5"])
    m.message == "A2 is 5, which repeats in its row or column." and conflicts(m.values) == 2 and score(m) == -50 and hash(m) == 8912260381332836578 and !m.won
}

expect {
    m = play(0, ["b3 5", "select a1", "4", "note c2 125", "note c2 1", "undo", "clear b3", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":10,\"y\":5}"])
    m.history == ["B3 5", "select A1", "A1 4", "note C2 125", "note C2 1", "undo", "B3 0", "select B2"] and m.message == "Selected B2." and hash(m) == 17011471582629283844
}

expect {
    m = play(0, ["note c2 125"])
    (List.get(m.notes, 11) ?? 0) == 38 and m.message == "Pencil marks in C2: 125." and update(update(m, 0, "c2 4"), 0, "note c2 3") == update(m, 0, "c2 4")
}

# A full first row of 1 to 5 shows five towers from the left and one from the
# right, against clues of 1 and 3.
expect {
    m = play(0, ["a1 1", "a2 2", "a3 3", "a4 4", "a5 5"])
    clues_off(m) == 2 and score(m) == 75 and status_line(m) == "Filled 5/25 · Conflicts 0 · Clues off 2 · Moves 5 · Score 75 · Hints 0" and hash(m) == 8784254576031383193
}

expect {
    m = play(0, ["new"])
    m.puzzle == 8748534153485358512 and digits(m.solution) == "3512412435243515124343512" and clue_text(m.clues.left) == "24312" and hash(m) == 5433697710598432429 and m.history == ["new"] and update(m, 0, "reset") == init(0)
}

expect grid_lines(play(0, ["select b2", "note c3 24"])) == ["       1  2  3  4  5", "       1  2  5  4  3", "     +---------------+", "A  1 | .  .  .  .  . | 3", "B  2 | . [.] .  .  . | 2", "C  4 | .  .  *  .  . | 1", "D  3 | .  .  .  .  . | 2", "E  2 | .  .  .  .  . | 2", "     +---------------+", "       2  2  1  2  2"]

expect {
    m = init(6)
    hash(m) == 14577879538695800701 and (List.get(grid_lines(m), 3) ?? "") == "A  2 | . (2) .  .  . | 1" and List.all(["a2 3", "clear a2", "note a2 1", "a2 1"], |bad| update(m, 0, bad) == m)
}

# Snapshots replay to the same grid and refuse tampering.
expect {
    m = play(3, ["a1 2", "note b2 35", "select c3", "5", "undo", "new", "d4 5"])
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
    List.all(["", "f1 2", "a6 2", "a1 6", "a1 0", "5", "clear a1", "note a1 6", "note a1 0", "note a1", "select z9", "undo", "reset", "next", "fly", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":5,\"y\":4}", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":21,\"y\":4}"], |bad| update(m, 0, bad) == m)
}

# A hint fills the first empty-or-wrong non-given cell with its solution
# height and costs 150: seed 0 opens 5, so one hint scores 25 - 150.
expect {
    m = play(0, ["hint"])
    digits(m.values) == "5000000000000000000000000" and m.hints == 1 and m.moves == 1 and score(m) == -125 and m.message == "Hint: A1 is 5 (-150)." and m.history == ["hint"]
}
expect {
    m = play(0, ["a1 1", "hint"])
    digits(m.values) == "5000000000000000000000000" and m.hints == 1 and score(m) == -125 and m.message == "Hint: A1 is 5 (-150)."
}
# Seed 6 gives A2, so the hint goes to A1 instead.
expect {
    m = play(6, ["hint"])
    digits(m.values) == "4200000000000000000000000" and m.message == "Hint: A1 is 4 (-150)."
}
# Undoing a hint restores the cell but does not refund the hint.
expect {
    m = play(0, ["hint", "undo"])
    digits(m.values) == "0000000000000000000000000" and m.hints == 1 and score(m) == -150
}

# Hinting every cell solves the puzzle at grade C, and hints then refuse.
expect {
    m = play(0, List.repeat("hint", 25))
    m.won and m.hints == 25 and m.moves == 25 and score(m) == -2625 and m.message == "Solved in 25 moves. Grade C · Score -2625." and update(m, 0, "hint") == m
}
expect grade(0) == "S" and grade(1) == "A" and grade(2) == "A" and grade(3) == "B" and grade(5) == "B" and grade(6) == "C"

# Next is refused before a win and deals the following puzzle after one.
expect update(init(0), 0, "next") == init(0)
expect {
    won = play(0, solve_commands(init(0)))
    m = update(won, 0, "next")
    !m.won and m.puzzle == 8748534153485358512 and m.hints == 0 and m.moves == 0 and m.message == "Next puzzle." and List.last(m.history) == Ok("next") and m.puzzle == play(0, ["new"]).puzzle
}

# Snapshots replay hints exactly, and the score and hint count are recorded
# without the solution.
expect {
    m = play(0, ["hint", "a2 4", "hint"])
    restore(snapshot(m)) == m and m.history == ["hint", "A2 4", "hint"] and score(m) == -225
}
expect {
    m = play(0, ["hint"])
    Str.contains(records(m), "\"score\":-125") and Str.contains(records(m), "\"hints\":1") and Str.contains(view(m), "[Hint] [Undo] [Next] [Reset]") and Str.contains(view(m), "Score -125")
}
