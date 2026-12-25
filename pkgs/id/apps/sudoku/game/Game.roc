import lib.RocJson
import lib.Pointer
import lib.RocList
import lib.RocText
import rng.Rng

## Sudoku: fill the 9x9 grid so every row, column and 3x3 box holds the
## digits 1 to 9 once each.
##
## Cells are row-major indices 0 to 80; text commands use 1-based rows and
## columns. The seed fixes the deal: a full solution is made by relabelling
## digits and shuffling bands, stacks, rows within bands and columns within
## stacks of a base grid, then clues are removed in a seeded order, and a
## clue stays removed only while a solution counter still finds exactly one
## solution. Easy keeps 40 clues, medium 32 and hard as few as 26.
##
## The player places digits and keeps pencil candidates. A placement that
## repeats a digit already in the same row, column or box counts as a
## mistake and stays highlighted until it is changed. The game is won when
## every cell is filled and no row, column or box repeats a digit; with one
## solution, that grid is the solution. The solution never appears in the
## view or the records before the win.
##
## Every move is a pure transition. An illegal move (a given cell, out of
## range, malformed, no change, or any move after the win) returns the
## state unchanged.

Model : {
    seed : U64,
    level : U64,
    solution : List(U64),
    givens : List(U64),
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

## 81 is "no cell": the selection before the first pick.
no_cell : U64
no_cell = 81

## ---- seeded randomness ---------------------------------------------------------

## Xorshift64; a zero state is replaced so the sequence never sticks at 0.

## Fisher-Yates shuffle driven by the generator.
shuffle : List(U64), U64 -> { items : List(U64), state : U64 }
shuffle = |items, state| {
    n = List.len(items)
    List.fold(RocList.range(0, n), { items, state }, |acc, k| {
        i = n - 1 - k
        if i == 0 {
            acc
        } else {
            s = Rng.step(acc.state)
            j = s % (i + 1)
            { items: swap(acc.items, i, j), state: s }
        }
    })
}

swap : List(U64), U64, U64 -> List(U64)
swap = |list, i, j| {
    a = List.get(list, i) ?? 0
    b = List.get(list, j) ?? 0
    RocList.replace_at(RocList.replace_at(list, i, b), j, a)
}

## Three permutations of 0..2, one per band or stack.
three_perms : U64 -> { perms : List(List(U64)), state : U64 }
three_perms = |state| List.fold(RocList.range(0, 3), { perms: [], state }, |acc, _k| {
    p = shuffle(RocList.range(0, 3), acc.state)
    { perms: List.append(acc.perms, p.items), state: p.state }
})

## ---- deal ------------------------------------------------------------------------

level_name : U64 -> Str
level_name = |level| if level == 1 { "easy" } else if level == 2 { "medium" } else { "hard" }

level_of : Str -> U64
level_of = |text| if text == "easy" { 1 } else if text == "medium" { 2 } else if text == "hard" { 3 } else { 0 }

clue_target : U64 -> U64
clue_target = |level| if level == 1 { 40 } else if level == 2 { 32 } else { 26 }

## A fresh game: the seed also picks the difficulty, so every level is
## reachable from the seed alone. `new <seed> <level>` picks it directly.
init : U64 -> Model
init = |seed| deal(seed, level_for_seed(seed))

level_for_seed : U64 -> U64
level_for_seed = |seed| 1 + seed % 3

deal : U64, U64 -> Model
deal = |seed, level| {
    solution = solved_grid(seed)
    order = shuffle(RocList.range(0, 81), Rng.step(U64.bitwise_xor(seed, 6364136223846793005)))
    fresh(seed, level, solution, carve(solution, order.items, clue_target(level)))
}

## The start of a game from its clues. Reset and restore rebuild from the
## clues, so they never repeat the carving search.
fresh : U64, U64, List(U64), List(U64) -> Model
fresh = |seed, level, solution, givens| {
    {
        seed,
        level,
        solution,
        givens,
        cells: givens,
        notes: List.repeat(0, 81),
        selected: no_cell,
        mistakes: 0,
        history: [],
        won: Bool.False,
    }
}

## A complete, valid grid: the base pattern under seeded digit relabelling,
## band, stack, row-in-band and column-in-stack shuffles and an optional
## transpose. Each of these keeps every row, column and box a permutation.
solved_grid : U64 -> List(U64)
solved_grid = |seed| {
    digits = shuffle(RocList.range(0, 9), Rng.step(U64.bitwise_xor(seed, 11400714819323198485)))
    bands = shuffle(RocList.range(0, 3), digits.state)
    stacks = shuffle(RocList.range(0, 3), bands.state)
    rows = three_perms(stacks.state)
    cols = three_perms(rows.state)
    flip = Rng.step(cols.state) % 2 == 1
    pick = |perm, i| List.get(perm, i) ?? 0
    within = |perms, band, i| List.get(List.get(perms, band) ?? [], i) ?? 0
    List.map(RocList.range(0, 81), |i| {
        r0 = i / 9
        c0 = i % 9
        r = if flip { c0 } else { r0 }
        c = if flip { r0 } else { c0 }
        sr = pick(bands.items, r / 3) * 3 + within(rows.perms, r / 3, r % 3)
        sc = pick(stacks.items, c / 3) * 3 + within(cols.perms, c / 3, c % 3)
        base = (sr * 3 + sr / 3 + sc) % 9
        pick(digits.items, base) + 1
    })
}

## Remove clues in the given order while the puzzle keeps one solution,
## until the target count of clues is reached or no clue can go.
carve : List(U64), List(U64), U64 -> List(U64)
carve = |solution, order, target| {
    done = List.fold(order, { grid: solution, clues: 81 }, |acc, i| {
        if acc.clues <= target {
            acc
        } else {
            trial = RocList.replace_at(acc.grid, i, 0)
            if count_solutions(trial, 2) == 1 { { grid: trial, clues: acc.clues - 1 } } else { acc }
        }
    })
    done.grid
}

## ---- solution counter ----------------------------------------------------------

## Bits 1 to 9 set.
all_digits : U64
all_digits = 1022

bit : U64 -> U64
bit = |d| List.get([1, 2, 4, 8, 16, 32, 64, 128, 256, 512], d) ?? 0

box_of : U64 -> U64
box_of = |i| (i / 27) * 3 + (i % 9) / 3

## Digits already used in each row, column and box.
used_masks : List(U64) -> { rows : List(U64), cols : List(U64), boxes : List(U64) }
used_masks = |grid| List.fold(RocList.range(0, 81), { rows: List.repeat(0, 9), cols: List.repeat(0, 9), boxes: List.repeat(0, 9) }, |acc, i| {
    v = List.get(grid, i) ?? 0
    if v == 0 {
        acc
    } else {
        b = bit(v)
        or_at = |list, k| RocList.replace_at(list, k, U64.bitwise_or(List.get(list, k) ?? 0, b))
        { rows: or_at(acc.rows, i / 9), cols: or_at(acc.cols, i % 9), boxes: or_at(acc.boxes, box_of(i)) }
    }
})

candidates_at : { rows : List(U64), cols : List(U64), boxes : List(U64) }, U64 -> U64
candidates_at = |m, i| {
    used = U64.bitwise_or(U64.bitwise_or(List.get(m.rows, i / 9) ?? 0, List.get(m.cols, i % 9) ?? 0), List.get(m.boxes, box_of(i)) ?? 0)
    U64.bitwise_xor(all_digits, U64.bitwise_and(used, all_digits))
}

popcount : U64 -> U64
popcount = |mask| List.fold(digit_list, 0, |n, d| if U64.bitwise_and(mask, bit(d)) != 0 { n + 1 } else { n })

digit_list : List(U64)
digit_list = [1, 2, 3, 4, 5, 6, 7, 8, 9]

## How many solutions the grid has, counting no further than `cap`.
## Backtracking on the empty cell with the fewest candidates. A grid whose
## digits already clash has none; checking that first keeps the search from
## exhausting every completion before the final check could reject it.
count_solutions : List(U64), U64 -> U64
count_solutions = |grid, cap| if List.is_empty(conflicts(grid)) { count_with(grid, used_masks(grid), cap) } else { 0 }

Masks : { rows : List(U64), cols : List(U64), boxes : List(U64) }

with_digit : Masks, U64, U64 -> Masks
with_digit = |m, i, d| {
    b = bit(d)
    or_at = |list, k| RocList.replace_at(list, k, U64.bitwise_or(List.get(list, k) ?? 0, b))
    { rows: or_at(m.rows, i / 9), cols: or_at(m.cols, i % 9), boxes: or_at(m.boxes, box_of(i)) }
}

count_with : List(U64), Masks, U64 -> U64
count_with = |grid, m, cap| {
    best = List.fold(RocList.range(0, 81), { idx: no_cell, cand: 0, n: 10 }, |acc, i| {
        if acc.n <= 1 or (List.get(grid, i) ?? 0) != 0 {
            acc
        } else {
            cand = candidates_at(m, i)
            k = popcount(cand)
            if k < acc.n { { idx: i, cand, n: k } } else { acc }
        }
    })
    if best.idx == no_cell {
        if grid_valid(grid) { 1 } else { 0 }
    } else if best.n == 0 {
        0
    } else {
        List.fold(digit_list, 0, |total, d| {
            if total >= cap or U64.bitwise_and(best.cand, bit(d)) == 0 {
                total
            } else {
                total + count_with(RocList.replace_at(grid, best.idx, d), with_digit(m, best.idx, d), cap - total)
            }
        })
    }
}

## ---- rules -----------------------------------------------------------------------

## The 20 cells sharing a row, column or box with cell i (box cells in
## the same row or column appear twice, which is harmless here).
peers : U64 -> List(U64)
peers = |i| {
    r = i / 9
    c = i % 9
    corner = (r / 3) * 27 + (c / 3) * 3
    all = List.concat(List.concat(List.map(RocList.range(0, 9), |k| r * 9 + k), List.map(RocList.range(0, 9), |k| k * 9 + c)), List.map(RocList.range(0, 9), |k| corner + (k / 3) * 9 + k % 3))
    List.keep_if(all, |j| j != i)
}

## True when the digit in cell i repeats in its row, column or box.
conflicted : List(U64), U64 -> Bool
conflicted = |cells, i| {
    v = List.get(cells, i) ?? 0
    v != 0 and List.any(peers(i), |j| (List.get(cells, j) ?? 0) == v)
}

conflicts : List(U64) -> List(U64)
conflicts = |cells| List.keep_if(RocList.range(0, 81), |i| conflicted(cells, i))

## Every cell filled and no unit repeats a digit.
grid_valid : List(U64) -> Bool
grid_valid = |cells| List.all(cells, |v| v >= 1 and v <= 9) and List.is_empty(conflicts(cells))

## ---- moves -----------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = RocText.lowercase(List.get(args, 0) ?? "")
    if command == "hint" and List.len(args) == 1 {
        apply_move(model, "hint")
    } else if command == "undo" and List.len(args) == 1 {
        undo_move(model)
    } else if command == "next" and List.len(args) == 1 {
        if model.won { deal(model.seed + 1, model.level) } else { model }
    } else if command == "reset" and List.len(args) == 1 {
        if List.is_empty(model.history) { model } else { fresh(model.seed, model.level, model.solution, model.givens) }
    } else if command == "new" and (List.len(args) == 2 or List.len(args) == 3) {
        new_game(model, List.get(args, 1) ?? "", RocText.lowercase(List.get(args, 2) ?? "easy"))
    } else if command == "" {
        model
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else if List.len(args) == 1 {
        shorthand(model, command)
    } else {
        apply_move(model, Str.join_with(List.map(args, RocText.lowercase), " "))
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
        spot = "${(model.selected / 9 + 1).to_str()} ${(model.selected % 9 + 1).to_str()}"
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
    Ok(d) => d >= 1 and d <= 9 and List.len(Str.to_utf8(text)) == 1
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
    i = r * 9 + c
    given = (List.get(model.givens, i) ?? 0) != 0
    current = List.get(model.cells, i) ?? 0
    note = List.get(model.notes, i) ?? 0
    if command == "hint" and List.len(args) == 1 {
        match hint_cell(model) {
            Ok(h) => {
                d = List.get(model.solution, h) ?? 0
                cells = RocList.replace_at(model.cells, h, d)
                Ok({ ..model, cells, notes: RocList.replace_at(model.notes, h, 0), selected: h, won: grid_valid(cells) })
            }
            Err(_) => Err(Illegal)
        }
    } else if r >= 9 or c >= 9 {
        Err(Illegal)
    } else if command == "select" and List.len(args) == 3 {
        if i == model.selected { Err(Illegal) } else { Ok({ ..model, selected: i }) }
    } else if command == "place" and List.len(args) == 4 {
        d_text = List.get(args, 3) ?? ""
        d = U64.from_str(d_text) ?? 0
        if given or !(is_digit_text(d_text)) or current == d {
            Err(Illegal)
        } else {
            cells = RocList.replace_at(model.cells, i, d)
            mistake = conflicted(cells, i)
            Ok({ ..model, cells, notes: RocList.replace_at(model.notes, i, 0), mistakes: if mistake { model.mistakes + 1 } else { model.mistakes }, won: grid_valid(cells) })
        }
    } else if command == "note" and List.len(args) == 4 {
        d_text = List.get(args, 3) ?? ""
        d = U64.from_str(d_text) ?? 0
        if given or current != 0 or !(is_digit_text(d_text)) {
            Err(Illegal)
        } else {
            Ok({ ..model, notes: RocList.replace_at(model.notes, i, U64.bitwise_xor(note, bit(d))) })
        }
    } else if command == "clear" and List.len(args) == 3 {
        if given {
            Err(Illegal)
        } else if current != 0 {
            Ok({ ..model, cells: RocList.replace_at(model.cells, i, 0) })
        } else if note != 0 {
            Ok({ ..model, notes: RocList.replace_at(model.notes, i, 0) })
        } else {
            Err(Illegal)
        }
    } else {
        Err(Illegal)
    }
}

## First own cell that does not yet hold its solution digit, for `hint`.
hint_cell : Model -> Try(U64, [Illegal])
hint_cell = |model| {
    hits = List.keep_if(RocList.range(0, 81), |i| (List.get(model.givens, i) ?? 0) == 0 and (List.get(model.cells, i) ?? 0) != (List.get(model.solution, i) ?? 0))
    match List.first(hits) {
        Ok(i) => Ok(i)
        Err(_) => Err(Illegal)
    }
}

hints_used : Model -> U64
hints_used = |model| List.count_if(model.history, |move| move == "hint")

## Live arcade score from the player's grid only: own filled cells pay,
## conflicts, mistakes and hints cost, solving pays a bonus.
score : Model -> I64
score = |model| {
    own = List.count_if(RocList.range(0, 81), |i| (List.get(model.givens, i) ?? 0) == 0 and (List.get(model.cells, i) ?? 0) != 0)
    bonus = if model.won { 500 } else { 0 }
    (own * 10).to_i64_wrap() - (List.len(conflicts(model.cells)) * 50).to_i64_wrap() - (model.mistakes * 25).to_i64_wrap() - (hints_used(model) * 150).to_i64_wrap() + bonus
}

grade : Model -> Str
grade = |model| if hints_used(model) == 0 { "S" } else if hints_used(model) <= 2 { "A" } else if hints_used(model) <= 5 { "B" } else { "C" }

## Undo by replaying the history without its last move; the truncated
## history is what snapshot saves, so restore agrees.
undo_move : Model -> Model
undo_move = |model|
    if model.won or List.is_empty(model.history) {
        model
    } else {
        start = fresh(model.seed, model.level, model.solution, model.givens)
        List.fold(List.drop_last(model.history, 1), start, |acc, move| apply_move(acc, move))
    }

## A 1-based row or column number as a 0-based index, or 9 when invalid.
coord : Str -> U64
coord = |text| match U64.from_str(text) {
    Ok(v) => if v >= 1 and v <= 9 { v - 1 } else { 9 }
    Err(_) => 9
}

## A primary click selects a cell and a secondary click clears it; x is
## the column and y the row, both 0-based.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        tap = Pointer.read(event)
        button = tap.button
        valid = tap.release and tap.is_click and (button == "primary" or button == "secondary")
        x = tap.x
        y = tap.y
        if !valid or x >= 9 or y >= 9 {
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
note_digits = |mask| Str.join_with(List.map(List.keep_if(RocList.range(1, 10), |d| U64.bitwise_and(mask, bit(d)) != 0), |d| d.to_str()), "")

view : Model -> Str
view = |model| {
    bad = conflicts(model.cells)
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
        parts = List.map(RocList.range(0, 3), |b| Str.join_with(List.map(RocList.range(0, 3), |k| cell_text(r * 9 + b * 3 + k)), ""))
        "${(r + 1).to_str()} ${Str.join_with(parts, "|")}"
    }
    rule = "  ---------+---------+---------"
    lines = List.fold(RocList.range(0, 9), [], |acc, r| {
        with_rule = if r == 3 or r == 6 { List.append(acc, rule) } else { acc }
        List.append(with_rule, row_line(r))
    })
    title = "SUDOKU ${level_name(model.level)} seed=${model.seed.to_str()}"
    header = "   1  2  3   4  5  6   7  8  9"
    filled = List.len(List.keep_if(model.cells, |v| v != 0))
    status =
        if model.won {
            "SOLVED in ${List.len(model.history).to_str()} moves with ${model.mistakes.to_str()} mistakes - score ${score(model).to_str()} grade ${grade(model)} - next deals again"
        } else {
            "Filled ${filled.to_str()}/81 - mistakes ${model.mistakes.to_str()} - moves ${List.len(model.history).to_str()} - score ${score(model).to_str()}"
        }
    selected_line =
        if model.selected == no_cell {
            "No cell selected"
        } else {
            notes = note_digits(List.get(model.notes, model.selected) ?? 0)
            given = (List.get(model.givens, model.selected) ?? 0) != 0
            kind = if given { "given" } else if notes == "" { "no notes" } else { "notes ${notes}" }
            "Selected row ${(model.selected / 9 + 1).to_str()} col ${(model.selected % 9 + 1).to_str()}: ${kind}"
        }
    help = "select|clear <row> <col>, place|note <row> <col> <1-9>, 1-9 or 0 or n<1-9> on the selected cell, hint (-150), undo, next after a win, reset, new <seed> [easy|medium|hard]"
    buttons = "[Hint] [Undo] [Next] [Reset]"
    Str.join_with(List.concat(List.concat([title, header], lines), [status, selected_line, help, buttons]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

grid_rows : List(U64) -> List(Str)
grid_rows = |cells| List.map(RocList.range(0, 9), |r| Str.join_with(List.map(List.sublist(cells, { start: r * 9, len: 9 }), |v| if v == 0 { "." } else { v.to_str() }), ""))

## The public projection: the givens, the player's digits and notes, and
## which cells clash. The solution itself is never included.
records : Model -> Str
records = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("sudoku") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "level", value: RocJson.String(level_name(model.level)) },
        { key: "givens", value: RocJson.from_strings(grid_rows(model.givens)) },
        { key: "cells", value: RocJson.from_strings(grid_rows(model.cells)) },
        { key: "notes", value: RocJson.from_strings(List.map(model.notes, note_digits)) },
        { key: "selected", value: RocJson.Number(model.selected.to_str()) },
        { key: "conflicts", value: RocJson.Array(List.map(conflicts(model.cells), |i| RocJson.Number(i.to_str()))) },
        { key: "mistakes", value: RocJson.Number(model.mistakes.to_str()) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "hints", value: RocJson.Number(hints_used(model).to_str()) },
        { key: "moves", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("sudoku") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "outcome", value: RocJson.String(if model.won { "won" } else { "in_progress" }) },
                { key: "summary", value: RocJson.String("${level_name(model.level)} in ${List.len(model.history).to_str()} moves, ${model.mistakes.to_str()} mistakes") },
            ]),
        },
    ]),
    "{}",
)

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: seed and level fix the deal and the history
## replays the moves. Cells, mistakes and won are kept as checks.
snapshot : Model -> Str
snapshot = |model| snapshot_with(model, grid_rows(model.givens))

snapshot_with : Model, List(Str) -> Str
snapshot_with = |model, givens_rows| RocJson.encode_or(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "level", value: RocJson.String(level_name(model.level)) },
        { key: "givens", value: RocJson.from_strings(givens_rows) },
        { key: "history", value: RocJson.from_strings(model.history) },
        { key: "cells", value: RocJson.from_strings(grid_rows(model.cells)) },
        { key: "mistakes", value: RocJson.Number(model.mistakes.to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
    ]),
    "{}",
)

## Rebuild from the seed's solution and the saved clues, then replay. The
## clues must be digits of that solution and at least the level's count.
## Any move that does not apply, or a check field that disagrees with the
## replay, restores a fresh seed-zero game.
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        level = level_of(RocJson.get_string_or(doc, "level", ""))
        well_formed = RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed") and level != 0
        if !well_formed {
            init(0)
        } else {
            seed = RocJson.get_number_u64_or(doc, "seed", 0)
            solution = solved_grid(seed)
            givens = parse_grid(RocJson.get_strings_or(doc, "givens", []))
            clues_fit = List.len(givens) == 81 and List.len(List.keep_if(givens, |v| v != 0)) >= clue_target(level) and List.all(RocList.range(0, 81), |i| {
                v = List.get(givens, i) ?? 0
                v == 0 or v == (List.get(solution, i) ?? 0)
            })
            base = fresh(seed, level, solution, givens)
            replayed = List.fold(RocJson.get_strings_or(doc, "history", []), { model: base, ok: Bool.True }, |acc, move| {
                next = apply_move(acc.model, move)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            m = replayed.model
            consistent = clues_fit and replayed.ok and RocJson.get_strings_or(doc, "cells", []) == grid_rows(m.cells) and RocJson.has_number_u64(doc, "mistakes") and RocJson.get_number_u64_or(doc, "mistakes", 0) == m.mistakes and RocJson.get_bool_or(doc, "won", Bool.False) == m.won
            if consistent { m } else { init(0) }
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

## Nine rows of nine characters, digits or "." for blank, as 81 cells; any
## other shape gives an empty list.
parse_grid : List(Str) -> List(U64)
parse_grid = |rows| {
    bytes = List.fold(rows, [], |acc, row| List.concat(acc, Str.to_utf8(row)))
    ok = List.len(rows) == 9 and List.len(bytes) == 81 and List.all(bytes, |b| b == 46 or (b >= 49 and b <= 57))
    if ok { List.map(bytes, |b| if b == 46 { 0 } else { (b - 48).to_u64() }) } else { [] }
}

## ---- deterministic test oracle -------------------------------------------------

## One `place` per empty cell, in reading order, from the solution.
solving_moves : Model -> List(Str)
solving_moves = |model| {
    empty = List.keep_if(RocList.range(0, 81), |i| (List.get(model.givens, i) ?? 0) == 0)
    List.map(empty, |i| "place ${(i / 9 + 1).to_str()} ${(i % 9 + 1).to_str()} ${(List.get(model.solution, i) ?? 0).to_str()}")
}

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

clue_count : Model -> U64
clue_count = |model| List.len(List.keep_if(model.givens, |v| v != 0))

## The first item that passes, or the fallback.
first_where : List(U64), U64, (U64 -> Bool) -> U64
first_where = |items, fallback, pass| List.fold(items, { found: Bool.False, value: fallback }, |acc, k| if !acc.found and pass(k) { { found: Bool.True, value: k } } else { acc }).value

## The first empty cell, 1-based, with its index.
first_empty : Model -> { r : U64, c : U64, i : U64 }
first_empty = |model| {
    i = first_where(RocList.range(0, 81), 81, |k| (List.get(model.givens, k) ?? 0) == 0)
    { r: i / 9 + 1, c: i % 9 + 1, i }
}

## Solved grids are valid, and differ by seed.
expect List.all(RocList.range(0, 12), |s| grid_valid(solved_grid(s)))
expect solved_grid(1) != solved_grid(2)

## The counter: a full grid has one solution, an emptied grid many, a
## clashing grid none.
expect count_solutions(solved_grid(4), 2) == 1
expect count_solutions(List.repeat(0, 81), 2) == 2
expect count_solutions(RocList.replace_at(RocList.replace_at(List.repeat(0, 81), 0, 5), 1, 5), 2) == 0

## Deal determinism, clue targets and one solution at every level.
expect deal(11, 2) == deal(11, 2)
expect init(3) == deal(3, 1) and level_for_seed(4) == 2 and level_for_seed(5) == 3
expect {
    games = List.map([1, 2, 3], |level| deal(7, level))
    counts = List.map(games, clue_count)
    sound = List.all(games, |g| count_solutions(g.givens, 2) == 1 and List.all(RocList.range(0, 81), |i| {
        v = List.get(g.givens, i) ?? 0
        v == 0 or v == (List.get(g.solution, i) ?? 0)
    }))
    sound and counts == [40, 32, 26]
}

## Illegal moves leave the state unchanged.
expect {
    g = deal(1, 2)
    gi = first_where(RocList.range(0, 81), 0, |k| (List.get(g.givens, k) ?? 0) != 0)
    given_spot = "${(gi / 9 + 1).to_str()} ${(gi % 9 + 1).to_str()}"
    e = first_empty(g)
    spot = "${e.r.to_str()} ${e.c.to_str()}"
    List.all(
        [
            "place ${given_spot} 1",
            "clear ${given_spot}",
            "note ${given_spot} 2",
            "place 0 1 3",
            "place 10 1 3",
            "place ${spot} 0",
            "place ${spot} 10",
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
    c = update(b, 0, "N7")
    d = update(c, 0, "n4")
    placed = update(d, 0, "6")
    cleared = update(placed, 0, "0")
    a.selected == e.i
    and (List.get(d.notes, e.i) ?? 0) == bit(7)
    and (List.get(placed.cells, e.i) ?? 0) == 6
    and (List.get(placed.notes, e.i) ?? 0) == 0
    and (List.get(cleared.cells, e.i) ?? 0) == 0
    and cleared.history == ["select ${spot}", "note ${spot} 4", "note ${spot} 7", "note ${spot} 4", "place ${spot} 6", "clear ${spot}"]
    and update(a, 0, "select ${spot}") == a
}
expect {
    g = deal(1, 1)
    e = first_empty(g)
    a = update(g, 0, Pointer.click("primary", e.c - 1, e.r - 1))
    b = update(a, 0, "place ${e.r.to_str()} ${e.c.to_str()} 3")
    c = update(b, 0, Pointer.click("secondary", e.c - 1, e.r - 1))
    a.selected == e.i and (List.get(c.cells, e.i) ?? 9) == 0 and update(g, 0, Pointer.click("middle", 0, 0)) == g and update(g, 0, Pointer.click("primary", 9, 0)) == g
}

## A digit that repeats in its row counts as a mistake and is highlighted.
expect {
    g = deal(2, 1)
    e = first_empty(g)
    row_cell = first_where(RocList.range(0, 9), 0, |k| (List.get(g.givens, (e.r - 1) * 9 + k) ?? 0) != 0)
    row_digit = List.get(g.givens, (e.r - 1) * 9 + row_cell) ?? 0
    bad = update(g, 0, "place ${e.r.to_str()} ${e.c.to_str()} ${row_digit.to_str()}")
    bad.mistakes == 1 and List.contains(conflicts(bad.cells), e.i) and Str.contains(view(bad), "!")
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
    moves = List.concat(["select ${spot}", "note ${spot} 1", "place ${spot} 9", "clear ${spot}"], List.take_first(solving_moves(g), 8))
    steps = List.fold(moves, [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    done = play(g, solving_moves(g))
    List.all(List.append(steps, done), |s| restore(snapshot(s)) == s) and done.won
}
expect {
    g = deal(21, 2)
    half = play(g, List.take_first(solving_moves(g), 20))
    rest = List.drop_first(solving_moves(g), 20)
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
expect {
    g = deal(2, 1)
    restore(snapshot_with(g, grid_rows(solved_grid(3)))) == init(0) and restore(snapshot_with(g, grid_rows(g.solution))) == init(0) and restore(snapshot_with(g, ["123"])) == init(0)
}

## Hidden information: before the win, no record or view holds the
## solution of an empty cell beyond what the player has entered.
expect {
    g = deal(8, 2)
    steps = List.fold(List.drop_last(solving_moves(g), 1), [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    full = Str.join_with(grid_rows(g.solution), "")
    List.all(steps, |s| !(Str.contains(records(s), full)) and !(Str.contains(view(s), "SOLVED")) and !(Str.contains(records(s), "solution")))
}
expect {
    g = deal(0, 1)
    Str.contains(records(play(g, solving_moves(g))), "\"outcome\":\"won\"") and Str.contains(view(g), "SUDOKU easy seed=0")
}

## Arcade pass: hint fills a correct cell at a score cost, undo replays
## without it, next only deals after a win, buttons are declared.
expect {
    g = init(0)
    hinted = update(g, 0, "hint")
    e = first_empty(g)
    (List.get(hinted.cells, e.i) ?? 0) == (List.get(g.solution, e.i) ?? 0) and hints_used(hinted) == 1 and score(hinted) == -140 and update(hinted, 0, "undo") == g and update(g, 0, "next") == g and Str.contains(view(g), "[Hint] [Undo] [Next] [Reset]") and restore(snapshot(hinted)) == hinted
}
expect {
    g = init(0)
    done = play(g, solving_moves(g))
    nxt = update(done, 0, "next")
    done.won and score(done) > 500 and grade(done) == "S" and nxt.seed == 1 and nxt.level == g.level and !nxt.won
}
