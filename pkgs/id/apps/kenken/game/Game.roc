import lib.RocJson
import lib.Pointer
import rng.Rng
import lib.RocList
import midway.HistorySave
import primitives.Cohort

# KenKen: a seeded 6x6 cage-arithmetic latin square. The seed shuffles the
# rows, columns and symbols of a cyclic latin square into a hidden solution,
# grows cages of one to four orthogonally connected cells over it and labels
# each cage with a target and an operation computed from that solution. The
# player wins when every row and column holds 1 to 6 once and every cage hits
# its target, whatever the hidden solution says. Score is live: clean cells
# and completed cages earn points, hints, rule-breaking mistakes and moves
# cost them, and solving banks the total into the next puzzle.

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
    Check,
    Invalid,
]

Model : {
    difficulty : Str,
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
    mistakes : U64,
    banked : U64,
    wins : U64,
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

help_line : Str
help_line = "B3 5 place, B3 0/clear B3 empty, note B3 125 pencil, select B3 then 5, hint, check, undo, next, reset restarts this puzzle"

goal_line : Str
goal_line = "Goal: 1-6 once in every row and column, every cage on target. +10 clean cell, +25 cage, +250 solve; hint -30, mistake -10, -1/move."

button_line : Str
button_line = "[Hint] [Undo] [Next] [Reset]"

# --- the puzzle ------------------------------------------------------------------

init : U64 -> Model
init = |seed| puzzle_model(seed, seed)

puzzle_model : U64, U64 -> Model
puzzle_model = |seed, puzzle| {
    made = generate(puzzle)
    {
        difficulty: "normal",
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
        mistakes: 0,
        banked: 0,
        wins: 0,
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

cage_of : Model, U64 -> Cage
cage_of = |model, cell| List.get(model.cages, (List.get(model.owner, cell) ?? 0).to_u64()) ?? { cells: [], op: 0, target: 0 }

## A cage is broken when it can no longer hit its target: full but wrong, a
## sum already too high for its empty cells, a product that cannot divide
## the target, or a lone difference/quotient partner that cannot exist.
cage_broken : Cage, List(U8) -> Bool
cage_broken = |cage, values| {
    vals = List.map(cage.cells, |c| (List.get(values, c) ?? 0).to_u64())
    empty = List.count_if(vals, |v| v == 0)
    if empty == 0 {
        !cage_holds(cage, values)
    } else if cage.op == 1 {
        List.fold(vals, 0, |s, v| s + v) + empty > cage.target
    } else if cage.op == 3 {
        product = List.fold(vals, 1, |p, v| if v == 0 { p } else { p * v })
        product > cage.target or cage.target % product != 0
    } else if cage.op == 2 and List.len(vals) - empty == 1 {
        v = List.fold(vals, 0, |s, w| s + w)
        v + cage.target > 6 and v <= cage.target
    } else if cage.op == 4 and List.len(vals) - empty == 1 {
        v = List.fold(vals, 0, |s, w| s + w)
        if cage.target == 0 { Bool.True } else { v * cage.target > 6 and v % cage.target != 0 }
    } else {
        Bool.False
    }
}

cages_complete : Model -> U64
cages_complete = |model| List.count_if(model.cages, |cage| cage_holds(cage, model.values))

broken_cages : Model -> U64
broken_cages = |model| List.count_if(model.cages, |cage| cage_broken(cage, model.values))

## Live score for the current puzzle, floored at zero so early mistakes
## never put the player in debt. Undo refunds nothing: moves, hints and
## mistakes already spent stay spent, so score cannot be farmed.
puzzle_score : Model -> U64
puzzle_score = |model| {
    clean = filled(model.values) - conflicts(model.values)
    bonus = if model.won { 250 } else { 0 }
    earned = clean * 10 + cages_complete(model) * 25 + bonus
    penalties = model.hints * 30 + model.mistakes * 10 + model.moves
    if earned > penalties { earned - penalties } else { 0 }
}

## Banked points from solved puzzles plus the current puzzle's score.
score : Model -> U64
score = |model| model.banked + puzzle_score(model)

# --- commands --------------------------------------------------------------------

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(parts) =>
            if parts.before == "difficulty" or parts.before == "DIFFICULTY" or parts.before == "Difficulty" {
                match Cohort.parse_difficulty(parts.after) {
                    Ok(d) => if d == "easy" or d == "normal" or d == "hard" { Ok(d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    match id_parse_diff_cmd(ev) {
        Ok(d) => { ..m, difficulty: d }
        Err(_) => {
            next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and next.difficulty == "normal" {
                { ..next, difficulty: m.difficulty }
            } else {
                next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _player, raw| {
    command = parse_command(raw)
    next = apply(model, command)
    if next == model {
        model
    } else {
        { ..next, history: List.append(model.history, canonical(model, command)) }
    }
}

## Nothing placed, noted, selected or spent yet: reset would change nothing.
is_fresh : Model -> Bool
is_fresh = |model| filled(model.values) == 0 and List.all(model.notes, |m| m == 0) and model.selected == no_cell and model.moves == 0 and model.hints == 0 and model.mistakes == 0 and !model.won

apply : Model, Command -> Model
apply = |model, command| match command {
    Reset =>
        if is_fresh(model) {
            model
        } else {
            fresh = puzzle_model(model.seed, model.puzzle)
            { ..fresh, banked: model.banked, wins: model.wins, message: "Restarted this puzzle. Banked ${model.banked.to_str()} kept." }
        }
    NewPuzzle => {
        fresh = puzzle_model(model.seed, Rng.step(model.puzzle))
        if model.won {
            { ..fresh, banked: score(model), wins: model.wins, message: "Banked ${score(model).to_str()} points. Next puzzle — good luck!" }
        } else {
            { ..fresh, banked: model.banked, wins: model.wins, message: "New puzzle. Banked ${model.banked.to_str()} kept." }
        }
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
    Check => { ..model, message: check_text(model) }
    Invalid => model
}

check_text : Model -> Str
check_text = |model|
    if model.won {
        "Check: solved, score ${score(model).to_str()}. Press next (or [Next]) for another puzzle."
    } else {
        "Check: ${conflicts(model.values).to_str()} conflicts, ${broken_cages(model).to_str()} broken cages, ${cages_complete(model).to_str()}/${List.len(model.cages).to_str()} cages complete, ${(36 - filled(model.values)).to_str()} cells empty. Score ${score(model).to_str()}."
    }

## The first cell a hint can cleanly fill: an empty cell whose solution
## digit neither clashes nor breaks its cage, else a wrongly filled cell
## that can be corrected the same way, else any empty or wrong cell (an
## earlier mistake is in the way and the hint says so).
hint_cell : Model -> U64
hint_cell = |model| {
    cells = List.map_with_index(List.repeat(0, 36), |_zero, i| i)
    clean = |cell| {
        digit = List.get(model.solution, cell) ?? 0
        values = RocList.replace_at(model.values, cell, digit)
        digit != (List.get(model.values, cell) ?? 0) and !clashes(values, cell) and !cage_broken(cage_of(model, cell), values)
    }
    first = |keep| List.fold(cells, no_cell, |found, cell| if found == no_cell and keep(cell) { cell } else { found })
    empty_clean = first(|cell| (List.get(model.values, cell) ?? 0) == 0 and clean(cell))
    wrong_clean = first(|cell| (List.get(model.values, cell) ?? 0) != 0 and clean(cell))
    any_open = first(|cell| (List.get(model.values, cell) ?? 0) != (List.get(model.solution, cell) ?? 0))
    if empty_clean != no_cell { empty_clean } else if wrong_clean != no_cell { wrong_clean } else { any_open }
}

## A hint places the solution digit for one cell, costs 30 points, counts
## as a move, and can be undone without refunding the cost.
hint : Model -> Model
hint = |model| {
    cell = hint_cell(model)
    if model.won or cell == no_cell {
        model
    } else {
        digit = List.get(model.solution, cell) ?? 0
        placed = place(model, cell, digit)
        base = { ..placed, hints: model.hints + 1, mistakes: model.mistakes }
        warning = if clashes(base.values, cell) or cage_broken(cage_of(base, cell), base.values) { " It still conflicts — an earlier entry needs fixing (check)." } else { "" }
        if base.won {
            { ..base, message: "Hint (-30): ${cell_name(cell)} is ${digit.to_str()}. Solved! Score ${score(base).to_str()}. Press next (or [Next]) for another puzzle." }
        } else {
            { ..base, message: "Hint (-30): ${cell_name(cell)} is ${digit.to_str()}. Score ${score(base).to_str()}.${warning}" }
        }
    }
}

## Writes a digit (or 0 to clear) into a cell, unless the puzzle is solved or
## the cell already holds it. A digit that repeats in its row or column or
## breaks its cage is a mistake (-10) and is called out at once; completing
## a cage is called out too.
place : Model, U64, U8 -> Model
place = |model, cell, digit| {
    old = List.get(model.values, cell) ?? 0
    if model.won or old == digit {
        model
    } else {
        values = RocList.replace_at(model.values, cell, digit)
        entry = { cell: cell, value: old, notes: List.get(model.notes, cell) ?? 0 }
        cage = cage_of(model, cell)
        clash = digit != 0 and clashes(values, cell)
        broken = digit != 0 and cage_broken(cage, values)
        mistake = if clash or broken { 1 } else { 0 }
        placed = { ..model, values: values, undo: List.append(model.undo, entry), moves: model.moves + 1, mistakes: model.mistakes + mistake }
        if solved(placed) {
            done = { ..placed, won: Bool.True, wins: model.wins + 1 }
            { ..done, message: "Solved in ${done.moves.to_str()} moves. Score ${score(done).to_str()}. Press next (or [Next]) for another puzzle." }
        } else if digit == 0 {
            { ..placed, message: "Cleared ${cell_name(cell)}." }
        } else if clash and broken {
            { ..placed, message: "${cell_name(cell)} is ${digit.to_str()}, which repeats in its row or column and breaks cage ${cage_label(cage)}. Mistake -10." }
        } else if clash {
            { ..placed, message: "${cell_name(cell)} is ${digit.to_str()}, which repeats in its row or column. Mistake -10." }
        } else if broken {
            { ..placed, message: "${cell_name(cell)} is ${digit.to_str()}, which breaks cage ${cage_label(cage)} — it can no longer hit its target. Mistake -10." }
        } else if cage_holds(cage, values) {
            { ..placed, message: "${cell_name(cell)} is ${digit.to_str()} — cage ${cage_label(cage)} complete." }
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
    Check => "check"
    Invalid => ""
}

cell_name : U64 -> Str
cell_name = |cell| {
    letter = bytes_to_str([(cell / 6 + 65).to_u8_wrap()], "?")
    "${letter}${(cell % 6 + 1).to_str()}"
}

mask_digits : U8 -> Str
mask_digits = |mask| {
    candidates = List.keep_if([1, 2, 3, 4, 5, 6], |d| U8.bitwise_and(mask, U8.shl_wrap(1, d)) != 0)
    if List.len(candidates) == 0 { "none" } else { Str.join_with(List.map(candidates, |d| d.to_str()), "") }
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
        } else if text == "reset" or text == "restart" or text == "[reset]" {
            Reset
        } else if text == "new" or text == "next" or text == "[next]" {
            NewPuzzle
        } else if text == "undo" or text == "[undo]" {
            UndoLast
        } else if text == "hint" or text == "[hint]" {
            Hint
        } else if text == "check" {
            Check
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
    cage = cage_of(model, cell)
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

## The grid starts on the second line and the goal, buttons and help sit
## below it, so pointer clicks keep mapping to the same cells.
view : Model -> Str
view = |model| {
    state = if model.won { "solved" } else { "playing" }
    title = "KENKEN 6x6  seed=${model.seed.to_str()}  puzzle ${model.puzzle.to_str()}  ${state}  score ${score(model).to_str()}"
    status = "Score ${score(model).to_str()} (banked ${model.banked.to_str()}) · Filled ${filled(model.values).to_str()}/36 · Cages ${cages_complete(model).to_str()}/${List.len(model.cages).to_str()} · Moves ${model.moves.to_str()}"
    trouble = "Conflicts ${conflicts(model.values).to_str()} · Broken cages ${broken_cages(model).to_str()} · Hints ${model.hints.to_str()} · Mistakes ${model.mistakes.to_str()} · Solved ${model.wins.to_str()}"
    "${title}\n${Str.join_with(grid_lines(model), "\n")}\n${status}\n${trouble}\n${goal_line}\n${model.message}\n${button_line}\n${help_line}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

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
id_raw_records = |model| {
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
        { key: "broken_cages", value: RocJson.Number(broken_cages(model).to_str()) },
        { key: "cages_complete", value: RocJson.Number(cages_complete(model).to_str()) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "puzzle_score", value: RocJson.Number(puzzle_score(model).to_str()) },
        { key: "banked", value: RocJson.Number(model.banked.to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "mistakes", value: RocJson.Number(model.mistakes.to_str()) },
        { key: "wins", value: RocJson.Number(model.wins.to_str()) },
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
            { key: "score", value: RocJson.Number(score(model).to_str()) },
            { key: "summary", value: RocJson.String("${filled(model.values).to_str()} of 36 cells, ${model.moves.to_str()} moves, score ${score(model).to_str()}") },
        ]) },
    ]), "{}")
}

## Canonical complete state: the seed and every accepted command, plus the
## hash, which must agree with a replay of the commands. The hash formula is
## unchanged from the first release and old histories hold only commands
## whose replay is unchanged ("next" canonicalizes to "new", and the old
## reset cleared history instead of entering it), so old snapshots restore.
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
id_raw_snapshot = |model| HistorySave.write(model.seed, model.history, hash(model))

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| HistorySave.restore(text, init, |m, line| update(m, 0, line), |m| m.history, hash)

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
    m.won and m.moves == 36 and m.wins == 1 and score(m) == 999 and m.message == "Solved in 36 moves. Score 999. Press next (or [Next]) for another puzzle." and hash(m) == 7812988116295317010 and update(m, 0, "a1 3") == m and update(m, 0, "undo") == m and update(m, 0, "hint") == m
}

expect {
    m = play(0, ["a1 5", "a2 5"])
    m.message == "A2 is 5, which repeats in its row or column. Mistake -10." and conflicts(m.values) == 2 and m.mistakes == 1 and score(m) == 13 and hash(m) == 1946966753760948077 and !m.won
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
    r = update(update(m, 0, "a1 1"), 0, "reset")
    m.puzzle == 8748534153485358512 and digits(m.solution) == "136452254631561243342165415326623514" and List.len(m.cages) == 16 and hash(m) == 8028114493970917080 and m.history == ["new"] and r.puzzle == m.puzzle and filled(r.values) == 0 and r.moves == 0 and r.history == ["new", "A1 1", "reset"] and restore(snapshot(r)) == r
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
    List.all(["", "g1 2", "a7 2", "a1 7", "a1 0", "5", "clear a1", "note a1 7", "note a1 0", "note a1", "select z9", "undo", "reset", "fly", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":1,\"y\":3}"], |bad| update(m, 0, bad) == m)
}

# Live score and a hint that costs 30, is undoable, and is not refunded.
expect {
    p = play(0, ["a1 5"])
    m = play(0, ["hint"])
    u = update(m, 0, "undo")
    score(init(0)) == 0 and score(p) == 34 and p.message == "A1 is 5 — cage 5 complete." and m.hints == 1 and m.moves == 1 and (List.get(m.values, 0) ?? 0) == 5 and score(m) == 4 and m.message == "Hint (-30): A1 is 5. Score 4." and m.history == ["hint"] and filled(u.values) == 0 and u.hints == 1 and score(u) == 0 and restore(snapshot(m)) == m
}

# A hint skips a cell its digit would clash with, and can correct the last
# wrong cell of a full grid to win.
expect {
    s = play(0, ["a1 4", "hint"])
    m = play(0, List.concat(List.drop_last(solve_commands(init(0)), 1), ["f6 5", "hint"]))
    (List.get(s.values, 2) ?? 0) == 6 and s.mistakes == 1 and s.message == "Hint (-30): A3 is 6. Score 0." and m.won and m.wins == 1 and m.hints == 1 and m.mistakes == 1 and m.moves == 37 and score(m) == 958 and m.message == "Hint (-30): F6 is 6. Solved! Score 958. Press next (or [Next]) for another puzzle."
}

# Breaking a cage without any row/column clash is still a called-out
# mistake, and check summarises the trouble.
expect {
    m = play(0, ["a2 1", "a3 2"])
    c = update(m, 0, "check")
    m.mistakes == 1 and broken_cages(m) == 1 and conflicts(m.values) == 0 and score(m) == 8 and m.message == "A3 is 2, which breaks cage 10+ — it can no longer hit its target. Mistake -10." and c.message == "Check: 0 conflicts, 1 broken cages, 0/17 cages complete, 34 cells empty. Score 8." and c.history == ["A2 1", "A3 2", "check"] and restore(snapshot(c)) == c
}

# Play to completion, bank the score with next, solve the next puzzle too,
# and reset keeps the banked total and the current puzzle.
expect {
    m1 = play(0, solve_commands(init(0)))
    m2 = update(m1, 0, "next")
    m3 = List.fold(solve_commands(m2), m2, |m, command| update(m, 0, command))
    m4 = update(m3, 0, "next")
    r = update(update(m4, 0, "a1 1"), 0, "reset")
    update(m1, 0, "check").message == "Check: solved, score 999. Press next (or [Next]) for another puzzle." and m2.banked == 999 and score(m2) == 999 and filled(m2.values) == 0 and m2.wins == 1 and List.len(m2.history) == 37 and m2.message == "Banked 999 points. Next puzzle — good luck!" and m3.won and m3.wins == 2 and score(m3) == 1973 and m4.banked == 1973 and filled(m4.values) == 0 and r.puzzle == m4.puzzle and r.banked == 1973 and r.wins == 2 and filled(r.values) == 0 and score(r) == 1973 and restore(snapshot(r)) == r
}

# The view declares the goal, live score and button row, records carry the
# score, and button text typed as a command works like the plain command.
expect {
    v = view(init(0))
    Str.contains(v, "[Hint] [Undo] [Next] [Reset]") and Str.contains(v, goal_line) and Str.contains(v, "Score 0 (banked 0)") and Str.contains(records(init(0)), "\"score\"") and Str.contains(records(init(0)), "\"hints\"") and play(0, ["[hint]"]) == play(0, ["hint"]) and play(0, ["[next]"]) == play(0, ["new"]) and play(0, ["next"]).history == ["new"] and play(0, ["a1 5", "[undo]"]) == play(0, ["a1 5", "undo"]) and play(0, ["a1 5", "restart"]) == play(0, ["a1 5", "reset"]) and play(0, ["[reset]"]) == init(0)
}

# Snapshots written before score, hints and next existed still restore:
# their hashes were computed by the unchanged hash over the same history.
expect {
    old_grid = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("0") },
        { key: "history", value: RocJson.from_strings(["A1 5", "A2 5"]) },
        { key: "hash", value: RocJson.String("1946966753760948077") },
    ]), "{}")
    old_new = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("0") },
        { key: "history", value: RocJson.from_strings(["new"]) },
        { key: "hash", value: RocJson.String("8028114493970917080") },
    ]), "{}")
    restore(old_grid) == play(0, ["a1 5", "a2 5"]) and score(restore(old_grid)) == 13 and restore(old_new) == play(0, ["new"]) and restore(old_new).banked == 0
}

# Score cannot be farmed by placing, undoing and replacing, or by
# hinting, undoing and hinting again: spent moves and hints stay spent.
expect {
    m = play(0, ["a1 5", "undo", "a1 5"])
    h = play(0, ["hint", "undo", "hint"])
    m.moves == 2 and score(m) == 33 and h.hints == 2 and h.moves == 2 and score(h) == 0
}

# Oracle (R4.16): selectable difficulty updates emitted Cohort fields in records().
expect {
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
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
