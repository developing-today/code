import lib.RocNum
import lib.RocJson
import lib.Pointer
import lib.RocList
import lib.RocText
import rng.Rng

## Killer Sudoku: fill the 9x9 grid so every row, column and 3x3 box holds
## the digits 1 to 9 once each, and the digits inside each dashed cage add
## up to its total without repeating.
##
## Cells are row-major indices 0 to 80; text commands use 1-based rows and
## columns. The seed fixes the deal: a full solution is made by relabelling
## digits and shuffling bands, stacks, rows and columns of a base grid; the
## grid is then cut into cages of one to four cells, grown from cells in a
## seeded order so no cage repeats a digit; then the solution's digits are
## removed in a seeded order, and a digit stays removed only while a solver
## that knows the cages still finds exactly one solution. Easy keeps 24
## given digits, medium 12 and hard as few as 6.
##
## The player places digits and keeps pencil candidates. A placement that
## repeats a digit in its row, column, box or cage, or pushes its cage past
## its total (or fills the cage to a different total), counts as a mistake
## and stays highlighted until it is changed. The game is won when every
## cell is filled with no repeat and every cage adds up. The solution never
## appears in the view or the records.
##
## Every move is a pure transition. An illegal move (a given cell, out of
## range, malformed, no change, or any move after the win) returns the
## state unchanged.
##
## Score is live: 10 per placed digit that clashes with nothing, 25 per
## completed cage the player touched, and a win bonus of 200 per level,
## less 15 per mistake and 30 per hint, never below zero. It is worked
## out from the board, so it never leaks whether a quiet digit is right.
## `hint` fills the selected cell (or the first cell still needing its
## digit) with the solution digit for that 30-point cost; the cost stays
## even if the hint is undone. `undo` takes back the last move, and
## `next` after a win deals the next seed at the same level.

Model : {
    seed : U64,
    level : U64,
    solution : List(U64),
    cage_of : List(U64),
    sums : List(U64),
    givens : List(U64),
    cells : List(U64),
    notes : List(U64),
    selected : U64,
    mistakes : U64,
    hints : U64,
    history : List(Str),
    won : Bool,
}

## The cage partition: the cage index of each cell and each cage's total.
Cages : { cage_of : List(U64), sums : List(U64) }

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

## 81 is "no cell": the selection before the first pick, and an unassigned
## cell while cages are grown.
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
clue_target = |level| if level == 1 { 24 } else if level == 2 { 12 } else { 6 }

## A fresh game: the seed also picks the difficulty, so every level is
## reachable from the seed alone. `new <seed> <level>` picks it directly.
init : U64 -> Model
init = |seed| deal(seed, level_for_seed(seed))

level_for_seed : U64 -> U64
level_for_seed = |seed| 1 + seed % 3

deal : U64, U64 -> Model
deal = |seed, level| {
    solution = solved_grid(seed)
    cages = make_cages(seed, solution)
    order = shuffle(RocList.range(0, 81), Rng.step(U64.bitwise_xor(seed, 6364136223846793005)))
    fresh(seed, level, solution, cages, carve(solution, cages, order.items, clue_target(level)))
}

## The start of a game from its givens. Reset and restore rebuild from the
## givens, so they never repeat the carving search.
fresh : U64, U64, List(U64), Cages, List(U64) -> Model
fresh = |seed, level, solution, cages, givens| {
    {
        seed,
        level,
        solution,
        cage_of: cages.cage_of,
        sums: cages.sums,
        givens,
        cells: givens,
        notes: List.repeat(0, 81),
        selected: no_cell,
        mistakes: 0,
        hints: 0,
        history: [],
        won: Bool.False,
    }
}

cages_of : Model -> Cages
cages_of = |model| { cage_of: model.cage_of, sums: model.sums }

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

## The orthogonal neighbours of a cell: up, down, left, right.
neighbours : U64 -> List(U64)
neighbours = |i| {
    r = i / 9
    c = i % 9
    up = if r > 0 { [i - 9] } else { [] }
    down = if r < 8 { [i + 9] } else { [] }
    left = if c > 0 { [i - 1] } else { [] }
    right = if c < 8 { [i + 1] } else { [] }
    List.concat(List.concat(up, down), List.concat(left, right))
}

## Cut the solved grid into cages. Cells are visited in a seeded order; an
## unassigned cell starts a cage with a seeded size of 2 to 4 and grows it
## one seeded neighbour at a time, never taking a digit the cage already
## holds. A cage that runs out of room stays smaller, down to one cell.
make_cages : U64, List(U64) -> Cages
make_cages = |seed, solution| {
    order = shuffle(RocList.range(0, 81), Rng.step(U64.bitwise_xor(seed, 7046029254386353131)))
    digit = |i| List.get(solution, i) ?? 0
    done = List.fold(order.items, { cage_of: List.repeat(no_cell, 81), sums: [], state: order.state }, |acc, i| {
        if (List.get(acc.cage_of, i) ?? 0) != no_cell {
            acc
        } else {
            k = List.len(acc.sums)
            s0 = Rng.step(acc.state)
            size = 2 + s0 % 3
            grown = List.fold(RocList.range(0, 3), { members: [i], cage_of: RocList.replace_at(acc.cage_of, i, k), state: s0 }, |g, _step| {
                if List.len(g.members) >= size {
                    g
                } else {
                    held = List.map(g.members, digit)
                    options = List.fold(g.members, [], |os, m| List.concat(os, List.keep_if(neighbours(m), |j| (List.get(g.cage_of, j) ?? 0) == no_cell and !(List.contains(held, digit(j))))))
                    if List.is_empty(options) {
                        g
                    } else {
                        s = Rng.step(g.state)
                        j = List.get(options, s % List.len(options)) ?? 0
                        { members: List.append(g.members, j), cage_of: RocList.replace_at(g.cage_of, j, k), state: s }
                    }
                }
            })
            total = List.fold(grown.members, 0, |t, m| t + digit(m))
            { cage_of: grown.cage_of, sums: List.append(acc.sums, total), state: grown.state }
        }
    })
    { cage_of: done.cage_of, sums: done.sums }
}

## Remove digits in the given order while the puzzle keeps one solution,
## until the target count of givens is reached or no digit can go.
carve : List(U64), Cages, List(U64), U64 -> List(U64)
carve = |solution, cages, order, target| {
    done = List.fold(order, { grid: solution, clues: 81 }, |acc, i| {
        if acc.clues <= target {
            acc
        } else {
            trial = RocList.replace_at(acc.grid, i, 0)
            if count_solutions(trial, cages, 2) == 1 { { grid: trial, clues: acc.clues - 1 } } else { acc }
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

## Digits already used in each row, column, box and cage, with each cage's
## remaining total and its count of empty cells.
Masks : { rows : List(U64), cols : List(U64), boxes : List(U64), used : List(U64), left : List(U64), open : List(U64) }

start_masks : List(U64), Cages -> Masks
start_masks = |grid, cages| {
    n = List.len(cages.sums)
    empty = { rows: List.repeat(0, 9), cols: List.repeat(0, 9), boxes: List.repeat(0, 9), used: List.repeat(0, n), left: cages.sums, open: List.repeat(0, n) }
    List.fold(RocList.range(0, 81), empty, |m, i| {
        v = List.get(grid, i) ?? 0
        if v == 0 {
            k = List.get(cages.cage_of, i) ?? 0
            { ..m, open: RocList.replace_at(m.open, k, (List.get(m.open, k) ?? 0) + 1) }
        } else {
            with_digit(m, cages, i, v, Bool.False)
        }
    })
}

## Record digit d in cell i; `fills` also counts one fewer empty cell in
## its cage (start_masks never counted a given as empty).
with_digit : Masks, Cages, U64, U64, Bool -> Masks
with_digit = |m, cages, i, d, fills| {
    b = bit(d)
    k = List.get(cages.cage_of, i) ?? 0
    or_at = |list, j| RocList.replace_at(list, j, U64.bitwise_or(List.get(list, j) ?? 0, b))
    {
        rows: or_at(m.rows, i / 9),
        cols: or_at(m.cols, i % 9),
        boxes: or_at(m.boxes, box_of(i)),
        used: or_at(m.used, k),
        left: RocList.replace_at(m.left, k, RocNum.sub_floor(List.get(m.left, k) ?? 0, d)),
        open: if fills { RocList.replace_at(m.open, k, RocNum.sub_floor(List.get(m.open, k) ?? 0, 1)) } else { m.open },
    }
}

## The smallest and largest totals of n distinct digits.
least : U64 -> U64
least = |n| n * (n + 1) / 2

most : U64 -> U64
most = |n| if n >= 9 { 45 } else { n * (19 - n) / 2 }

## Digits that cell i may still take: not used in its row, column, box or
## cage, and leaving a total the rest of the cage can still make.
candidates_at : Masks, Cages, U64 -> U64
candidates_at = |m, cages, i| {
    k = List.get(cages.cage_of, i) ?? 0
    taken = U64.bitwise_or(U64.bitwise_or(List.get(m.rows, i / 9) ?? 0, List.get(m.cols, i % 9) ?? 0), U64.bitwise_or(List.get(m.boxes, box_of(i)) ?? 0, List.get(m.used, k) ?? 0))
    left = List.get(m.left, k) ?? 0
    others = RocNum.sub_floor(List.get(m.open, k) ?? 0, 1)
    List.fold(digit_list, 0, |mask, d| {
        free = U64.bitwise_and(taken, bit(d)) == 0
        fits =
            if d > left {
                Bool.False
            } else if others == 0 {
                left == d
            } else {
                rest = left - d
                rest >= least(others) and rest <= most(others)
            }
        if free and fits { U64.bitwise_or(mask, bit(d)) } else { mask }
    })
}

popcount : U64 -> U64
popcount = |mask| List.fold(digit_list, 0, |n, d| if U64.bitwise_and(mask, bit(d)) != 0 { n + 1 } else { n })

digit_list : List(U64)
digit_list = [1, 2, 3, 4, 5, 6, 7, 8, 9]

## How many solutions the grid has under the cages, counting no further
## than `cap`. Backtracking on the empty cell with the fewest candidates.
count_solutions : List(U64), Cages, U64 -> U64
count_solutions = |grid, cages, cap| if clashes(grid, cages) { 0 } else { count_with(grid, cages, start_masks(grid, cages), cap) }

## Two equal digits in a row, column, box or cage, or a cage already past
## its total. Checked before searching, so a clashing grid fails at once
## rather than after every completion has been tried.
clashes : List(U64), Cages -> Bool
clashes = |grid, cages| List.any(RocList.range(0, 81), |i| {
    v = List.get(grid, i) ?? 0
    k = List.get(cages.cage_of, i) ?? 0
    over = List.fold(members(cages, k), 0, |t, j| t + (List.get(grid, j) ?? 0)) > (List.get(cages.sums, k) ?? 0)
    v != 0 and (List.any(peers(i), |j| (List.get(grid, j) ?? 0) == v) or List.any(members(cages, k), |j| j != i and (List.get(grid, j) ?? 0) == v) or over)
})

count_with : List(U64), Cages, Masks, U64 -> U64
count_with = |grid, cages, m, cap| {
    best = List.fold(RocList.range(0, 81), { idx: no_cell, cand: 0, n: 10 }, |acc, i| {
        if acc.n <= 1 or (List.get(grid, i) ?? 0) != 0 {
            acc
        } else {
            cand = candidates_at(m, cages, i)
            k = popcount(cand)
            if k < acc.n { { idx: i, cand, n: k } } else { acc }
        }
    })
    if best.idx == no_cell {
        if solved(grid, cages) { 1 } else { 0 }
    } else if best.n == 0 {
        0
    } else {
        List.fold(digit_list, 0, |total, d| {
            if total >= cap or U64.bitwise_and(best.cand, bit(d)) == 0 {
                total
            } else {
                total + count_with(RocList.replace_at(grid, best.idx, d), cages, with_digit(m, cages, best.idx, d, Bool.True), cap - total)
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

## The cells of cage k.
members : Cages, U64 -> List(U64)
members = |cages, k| List.keep_if(RocList.range(0, 81), |j| (List.get(cages.cage_of, j) ?? no_cell) == k)

## A cage is broken when its digits already pass its total, or it is full
## and adds up to something else.
cage_broken : List(U64), Cages, U64 -> Bool
cage_broken = |cells, cages, k| {
    mine = members(cages, k)
    total = List.fold(mine, 0, |t, j| t + (List.get(cells, j) ?? 0))
    full = List.all(mine, |j| (List.get(cells, j) ?? 0) != 0)
    target = List.get(cages.sums, k) ?? 0
    total > target or (full and total != target)
}

## True when the digit in cell i repeats in its row, column, box or cage,
## or its cage is broken.
conflicted : List(U64), Cages, U64 -> Bool
conflicted = |cells, cages, i| {
    v = List.get(cells, i) ?? 0
    k = List.get(cages.cage_of, i) ?? 0
    v != 0 and (List.any(peers(i), |j| (List.get(cells, j) ?? 0) == v) or List.any(members(cages, k), |j| j != i and (List.get(cells, j) ?? 0) == v) or cage_broken(cells, cages, k))
}

conflicts : List(U64), Cages -> List(U64)
conflicts = |cells, cages| List.keep_if(RocList.range(0, 81), |i| conflicted(cells, cages, i))

## Every cell filled, no unit or cage repeats a digit and every cage adds up.
solved : List(U64), Cages -> Bool
solved = |cells, cages| List.all(cells, |v| v >= 1 and v <= 9) and List.is_empty(conflicts(cells, cages))
## ---- moves -----------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = RocText.lowercase(List.get(args, 0) ?? "")
    if command == "reset" and List.len(args) == 1 {
        if List.is_empty(model.history) { model } else { fresh(model.seed, model.level, model.solution, cages_of(model), model.givens) }
    } else if command == "hint" and List.len(args) == 1 {
        hint_move(model)
    } else if command == "undo" and List.len(args) == 1 {
        undo_move(model)
    } else if command == "next" and List.len(args) == 1 {
        if model.won { deal(if model.seed == 18446744073709551615 { 0 } else { model.seed + 1 }, model.level) } else { model }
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

## Fill one cell with its solution digit: the selected cell when it still
## needs it, otherwise the first such cell in reading order. Recorded as
## the canonical `hint <row> <col> <digit>` move so snapshots replay it.
hint_move : Model -> Model
hint_move = |model| {
    needs = |i| (List.get(model.givens, i) ?? 0) == 0 and (List.get(model.cells, i) ?? 0) != (List.get(model.solution, i) ?? 0)
    first = List.fold(RocList.range(0, 81), no_cell, |acc, i| if acc == no_cell and needs(i) { i } else { acc })
    target = if model.selected != no_cell and needs(model.selected) { model.selected } else { first }
    if model.won or target == no_cell {
        model
    } else {
        apply_move(model, "hint ${(target / 9 + 1).to_str()} ${(target % 9 + 1).to_str()} ${(List.get(model.solution, target) ?? 0).to_str()}")
    }
}

## Take back the last recorded move by replaying the rest of the history
## from the deal. Hints already paid for stay paid.
undo_move : Model -> Model
undo_move = |model| {
    if List.is_empty(model.history) {
        model
    } else {
        replayed = List.fold(List.drop_last(model.history, 1), fresh(model.seed, model.level, model.solution, cages_of(model), model.givens), |m, move| apply_move(m, move))
        { ..replayed, hints: if model.hints > replayed.hints { model.hints } else { replayed.hints } }
    }
}

## Live score from the board alone (see the header): clash-free placed
## digits and completed cages earn, mistakes and hints cost.
score : Model -> U64
score = |model| {
    bad = conflicts(model.cells, cages_of(model))
    placed = List.len(List.keep_if(RocList.range(0, 81), |i| (List.get(model.cells, i) ?? 0) != 0 and (List.get(model.givens, i) ?? 0) == 0 and !(List.contains(bad, i))))
    done_cages = List.len(List.keep_if(RocList.range(0, List.len(model.sums)), |k| {
        mine = members(cages_of(model), k)
        List.all(mine, |j| (List.get(model.cells, j) ?? 0) != 0 and !(List.contains(bad, j))) and List.any(mine, |j| (List.get(model.givens, j) ?? 0) == 0)
    }))
    earned = placed * 10 + done_cages * 25 + (if model.won { model.level * 200 } else { 0 })
    RocNum.sub_floor(earned, model.mistakes * 15 + model.hints * 30)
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
    if r >= 9 or c >= 9 {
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
            cages = cages_of(model)
            mistake = conflicted(cells, cages, i)
            Ok({ ..model, cells, notes: RocList.replace_at(model.notes, i, 0), mistakes: if mistake { model.mistakes + 1 } else { model.mistakes }, won: solved(cells, cages) })
        }
    } else if command == "hint" and List.len(args) == 4 {
        d_text = List.get(args, 3) ?? ""
        d = U64.from_str(d_text) ?? 0
        if given or !(is_digit_text(d_text)) or current == d or d != (List.get(model.solution, i) ?? 0) {
            Err(Illegal)
        } else {
            cells = RocList.replace_at(model.cells, i, d)
            Ok({ ..model, cells, notes: RocList.replace_at(model.notes, i, 0), selected: i, hints: model.hints + 1, won: solved(cells, cages_of(model)) })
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

## A cage's label in the map: a to z, then A to Z, then 0 to 9, then #.
cage_label : U64 -> Str
cage_label = |k| {
    alphabet = Str.to_utf8("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789")
    Str.from_utf8([List.get(alphabet, k) ?? 35]) ?? "#"
}

## The running total of a cage: digits placed so far and empty cells left.
cage_progress : Model, U64 -> { placed : U64, open : U64 }
cage_progress = |model, k| List.fold(members(cages_of(model), k), { placed: 0, open: 0 }, |acc, j| {
    v = List.get(model.cells, j) ?? 0
    if v == 0 { { ..acc, open: acc.open + 1 } } else { { ..acc, placed: acc.placed + v } }
})

view : Model -> Str
view = |model| {
    bad = conflicts(model.cells, cages_of(model))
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
    label_at = |i| cage_label(List.get(model.cage_of, i) ?? 0)
    row_line = |r| {
        parts = List.map(RocList.range(0, 3), |b| Str.join_with(List.map(RocList.range(0, 3), |k| cell_text(r * 9 + b * 3 + k)), ""))
        map = List.map(RocList.range(0, 3), |b| Str.join_with(List.map(RocList.range(0, 3), |k| label_at(r * 9 + b * 3 + k)), " "))
        "${(r + 1).to_str()} ${Str.join_with(parts, "|")}    ${Str.join_with(map, " | ")}"
    }
    rule = "  ---------+---------+---------    ------+-------+------"
    lines = List.fold(RocList.range(0, 9), [], |acc, r| {
        with_rule = if r == 3 or r == 6 { List.append(acc, rule) } else { acc }
        List.append(with_rule, row_line(r))
    })
    title = "KILLER SUDOKU ${level_name(model.level)} seed=${model.seed.to_str()}"
    header = "   1  2  3   4  5  6   7  8  9     cages"
    totals = List.map_with_index(model.sums, |total, k| "${cage_label(k)}=${total.to_str()}")
    total_lines = List.map(RocList.range(0, (List.len(totals) + 11) / 12), |n| "Cage totals: ${Str.join_with(List.sublist(totals, { start: n * 12, len: 12 }), " ")}")
    filled = List.len(List.keep_if(model.cells, |v| v != 0))
    status =
        if model.won {
            "SOLVED in ${List.len(model.history).to_str()} moves with ${model.mistakes.to_str()} mistakes and ${model.hints.to_str()} hints - score ${score(model).to_str()} - [Next] deals the next seed at ${level_name(model.level)}"
        } else {
            "Filled ${filled.to_str()}/81 - score ${score(model).to_str()} - mistakes ${model.mistakes.to_str()} - hints ${model.hints.to_str()} - moves ${List.len(model.history).to_str()}"
        }
    conflict_line =
        if List.is_empty(bad) {
            "No conflicts"
        } else {
            spots = Str.join_with(List.map(bad, |i| "r${(i / 9 + 1).to_str()}c${(i % 9 + 1).to_str()}"), ", ")
            "Conflicts (!) at ${spots}: a digit repeats in its row, column, box or cage, or its cage total is broken - clear or change it"
        }
    selected_line =
        if model.selected == no_cell {
            "No cell selected"
        } else {
            notes = note_digits(List.get(model.notes, model.selected) ?? 0)
            given = (List.get(model.givens, model.selected) ?? 0) != 0
            kind = if given { "given" } else if notes == "" { "no notes" } else { "notes ${notes}" }
            k = List.get(model.cage_of, model.selected) ?? 0
            target = List.get(model.sums, k) ?? 0
            progress = cage_progress(model, k)
            size = List.len(members(cages_of(model), k))
            cage_text = "cage ${cage_label(k)} total ${target.to_str()} over ${size.to_str()} cells, ${progress.placed.to_str()} placed, ${RocNum.sub_floor(target, progress.placed).to_str()} to go in ${progress.open.to_str()} empty"
            "Selected row ${(model.selected / 9 + 1).to_str()} col ${(model.selected % 9 + 1).to_str()}: ${kind}; ${cage_text}"
        }
    goal = "Goal: every row, column and box holds 1-9 once each; cage digits never repeat and add up to the cage total"
    buttons = "[Hint] [Undo] [Next] [Reset]"
    help = "select|clear <row> <col>, place|note <row> <col> <1-9>, 1-9 or 0 or n<1-9> on the selected cell, hint (-30 score), undo, next (after a win), reset, new <seed> [easy|medium|hard]"
    Str.join_with(List.concat(List.concat(List.concat([title, goal, header], lines), total_lines), [status, conflict_line, selected_line, buttons, help]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

grid_rows : List(U64) -> List(Str)
grid_rows = |cells| List.map(RocList.range(0, 9), |r| Str.join_with(List.map(List.sublist(cells, { start: r * 9, len: 9 }), |v| if v == 0 { "." } else { v.to_str() }), ""))

## The public projection: the givens, the cage map and totals, the
## player's digits and notes, and which cells clash. The solution itself is never included.
records : Model -> Str
records = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("killer-sudoku") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "level", value: RocJson.String(level_name(model.level)) },
        { key: "givens", value: RocJson.from_strings(grid_rows(model.givens)) },
        { key: "cage_of", value: RocJson.Array(List.map(model.cage_of, |k| RocJson.Number(k.to_str()))) },
        { key: "cage_sums", value: RocJson.Array(List.map(model.sums, |t| RocJson.Number(t.to_str()))) },
        { key: "cells", value: RocJson.from_strings(grid_rows(model.cells)) },
        { key: "notes", value: RocJson.from_strings(List.map(model.notes, note_digits)) },
        { key: "selected", value: RocJson.Number(model.selected.to_str()) },
        { key: "conflicts", value: RocJson.Array(List.map(conflicts(model.cells, cages_of(model)), |i| RocJson.Number(i.to_str()))) },
        { key: "mistakes", value: RocJson.Number(model.mistakes.to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "moves", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("killer-sudoku") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "outcome", value: RocJson.String(if model.won { "won" } else { "in_progress" }) },
                { key: "summary", value: RocJson.String("${level_name(model.level)} in ${List.len(model.history).to_str()} moves, ${model.mistakes.to_str()} mistakes, ${model.hints.to_str()} hints, score ${score(model).to_str()}") },
            ]),
        },
    ]),
    "{}",
)

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: seed and level fix the deal and the history
## replays the moves. Cells, mistakes, hints and won are kept as checks;
## hints is optional on restore, so snapshots written before hints
## existed (no hints field, no hint moves) still restore.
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
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
    ]),
    "{}",
)

## Rebuild the seed's solution and cages and the saved givens, then replay.
## The givens must be digits of that solution and at least the level's count.
## Any move that does not apply, or a check field that disagrees with the
## replay, restores a fresh seed-zero game. Saved hints may exceed the
## replayed count, since undoing a hint does not refund it.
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
            cages = make_cages(seed, solution)
            givens = parse_grid(RocJson.get_strings_or(doc, "givens", []))
            clues_fit = List.len(givens) == 81 and List.len(List.keep_if(givens, |v| v != 0)) >= clue_target(level) and List.all(RocList.range(0, 81), |i| {
                v = List.get(givens, i) ?? 0
                v == 0 or v == (List.get(solution, i) ?? 0)
            })
            base = fresh(seed, level, solution, cages, givens)
            replayed = List.fold(RocJson.get_strings_or(doc, "history", []), { model: base, ok: Bool.True }, |acc, move| {
                next = apply_move(acc.model, move)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            m = replayed.model
            saved_hints = RocJson.get_number_u64_or(doc, "hints", m.hints)
            consistent = clues_fit and replayed.ok and RocJson.get_strings_or(doc, "cells", []) == grid_rows(m.cells) and RocJson.has_number_u64(doc, "mistakes") and RocJson.get_number_u64_or(doc, "mistakes", 0) == m.mistakes and saved_hints >= m.hints and RocJson.get_bool_or(doc, "won", Bool.False) == m.won
            if consistent { { ..m, hints: saved_hints } } else { init(0) }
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

## Every cell sits in exactly one cage, every cage is connected-grown from
## distinct digits of the solution, and the totals match.
cages_sound : U64 -> Bool
cages_sound = |seed| {
    solution = solved_grid(seed)
    cages = make_cages(seed, solution)
    n = List.len(cages.sums)
    List.all(cages.cage_of, |k| k < n) and List.all(RocList.range(0, n), |k| {
        mine = members(cages, k)
        held = List.map(mine, |j| List.get(solution, j) ?? 0)
        size = List.len(mine)
        distinct = List.all(held, |d| List.len(List.keep_if(held, |e| e == d)) == 1)
        size >= 1 and size <= 4 and distinct and List.fold(held, 0, |t, d| t + d) == (List.get(cages.sums, k) ?? 0)
    })
}

## Solved grids are valid, and differ by seed; cages partition them soundly
## and the solution satisfies them.
expect List.all(RocList.range(0, 12), |s| {
    g = solved_grid(s)
    cages_sound(s) and solved(g, make_cages(s, g))
})
expect solved_grid(1) != solved_grid(2) and make_cages(1, solved_grid(1)) != make_cages(2, solved_grid(2))

## The counter: a full grid has one solution, a grid with no digits under
## the cages has one or more, a clashing grid none.
expect {
    g = solved_grid(4)
    cages = make_cages(4, g)
    clash = RocList.replace_at(RocList.replace_at(List.repeat(0, 81), 0, 5), 1, 5)
    count_solutions(g, cages, 2) == 1 and count_solutions(RocList.replace_at(RocList.replace_at(g, 0, 0), 1, 0), cages, 2) == 1 and count_solutions(RocList.replace_at(g, 0, 0), { ..cages, sums: List.map(cages.sums, |t| t + 1) }, 2) == 0 and count_solutions(clash, cages, 2) == 0
}

## Candidates respect the cage: the last empty cell of a cage can only
## take the digit that completes its total.
expect {
    g = solved_grid(5)
    cages = make_cages(5, g)
    trial = RocList.replace_at(g, 40, 0)
    candidates_at(start_masks(trial, cages), cages, 40) == bit(List.get(g, 40) ?? 0)
}

## Deal determinism, clue targets and one solution at every level.
expect deal(11, 2) == deal(11, 2)
expect init(3) == deal(3, 1) and level_for_seed(4) == 2 and level_for_seed(5) == 3
expect {
    games = List.map([1, 2, 3], |level| deal(7, level))
    counts = List.map(games, clue_count)
    sound = List.all(games, |g| count_solutions(g.givens, cages_of(g), 2) == 1 and List.all(RocList.range(0, 81), |i| {
        v = List.get(g.givens, i) ?? 0
        v == 0 or v == (List.get(g.solution, i) ?? 0)
    }))
    sound and counts == [24, 12, 6]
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
            "undo",
            "next",
            "hint x",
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
    and Str.contains(view(a), "cage ")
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
    bad.mistakes == 1 and List.contains(conflicts(bad.cells, cages_of(bad)), e.i) and Str.contains(view(bad), "!")
}

## A full cage that adds up to the wrong total is broken and blocks the win
## even when no digit repeats in it.
expect {
    g = deal(6, 1)
    cages = cages_of(g)
    i = first_where(RocList.range(0, 81), 81, |k| List.len(members(cages, List.get(g.cage_of, k) ?? 0)) >= 2)
    k = List.get(g.cage_of, i) ?? 0
    d = List.get(g.solution, i) ?? 1
    others = List.map(List.keep_if(members(cages, k), |j| j != i), |j| List.get(g.solution, j) ?? 0)
    swapped = first_where(digit_list, 0, |e| e != d and !(List.contains(others, e)))
    tweaked = RocList.replace_at(g.solution, i, swapped)
    swapped != 0 and cage_broken(tweaked, cages, k) and !(cage_broken(g.solution, cages, k)) and !(solved(tweaked, cages)) and play(g, solving_moves(g)).won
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
    restore(snapshot_with(g, grid_rows(solved_grid(3)))) == init(0) and restore(snapshot_with(g, grid_rows(List.repeat(0, 81)))) == init(0) and restore(snapshot_with(g, ["123"])) == init(0)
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
    Str.contains(records(play(g, solving_moves(g))), "\"outcome\":\"won\"") and Str.contains(view(g), "KILLER SUDOKU easy seed=0") and Str.contains(view(g), "Cage totals: a=")
}

## Live score, goal and button row in the view, score in the records, and
## a named conflict line when a placement clashes. The line names every
## clashing cell in reading order, so the given the placement repeats can
## come before the placed cell itself.
expect {
    g = deal(2, 1)
    e = first_empty(g)
    placed = update(g, 0, List.first(solving_moves(g)) ?? "")
    row_cell = first_where(RocList.range(0, 9), 0, |k| (List.get(g.givens, (e.r - 1) * 9 + k) ?? 0) != 0)
    row_digit = List.get(g.givens, (e.r - 1) * 9 + row_cell) ?? 0
    bad = update(g, 0, "place ${e.r.to_str()} ${e.c.to_str()} ${row_digit.to_str()}")
    score(g) == 0
    and score(placed) > 0
    and score(bad) == 0
    and Str.contains(view(g), "Goal: every row, column and box")
    and Str.contains(view(g), "[Hint] [Undo] [Next] [Reset]")
    and Str.contains(view(placed), "score ${score(placed).to_str()}")
    and Str.contains(view(g), "No conflicts")
    and Str.contains(view(bad), "Conflicts (!) at ")
    and Str.contains(view(bad), "r${e.r.to_str()}c${e.c.to_str()}")
    and Str.contains(view(bad), "r${e.r.to_str()}c${(row_cell + 1).to_str()}")
    and Str.contains(records(placed), "\"score\":${score(placed).to_str()}")
    and Str.contains(records(placed), "\"hints\":0")
}

## Hint fills the first cell still needing its digit, or the selected
## one, records the canonical move, and costs score against placing the
## same digit by hand.
expect {
    g = deal(3, 1)
    e = first_empty(g)
    hinted = update(g, 0, "hint")
    manual = update(g, 0, List.first(solving_moves(g)) ?? "")
    other = first_where(RocList.range(0, 81), 81, |k| k != e.i and (List.get(g.givens, k) ?? 0) == 0)
    picked = update(update(g, 0, "select ${(other / 9 + 1).to_str()} ${(other % 9 + 1).to_str()}"), 0, "Hint")
    (List.get(hinted.cells, e.i) ?? 0) == (List.get(g.solution, e.i) ?? 0)
    and hinted.hints == 1
    and hinted.selected == e.i
    and hinted.history == ["hint ${e.r.to_str()} ${e.c.to_str()} ${(List.get(g.solution, e.i) ?? 0).to_str()}"]
    and score(manual) > score(hinted)
    and (List.get(picked.cells, other) ?? 0) == (List.get(g.solution, other) ?? 0)
    and picked.selected == other
}

## Undo takes back the last move only, keeps a paid hint paid, and can
## step back from the win so the last digit can be placed again.
expect {
    g = deal(4, 1)
    e = first_empty(g)
    spot = "${e.r.to_str()} ${e.c.to_str()}"
    selected = update(g, 0, "select ${spot}")
    placed = update(selected, 0, List.first(solving_moves(g)) ?? "")
    hinted = update(g, 0, "hint")
    done = play(g, solving_moves(g))
    stepped_back = update(done, 0, "undo")
    update(placed, 0, "undo") == selected
    and update(selected, 0, "undo") == g
    and update(g, 0, "undo") == g
    and (List.get(update(hinted, 0, "undo").cells, e.i) ?? 9) == 0
    and update(hinted, 0, "undo").hints == 1
    and !(stepped_back.won)
    and update(stepped_back, 0, List.last(solving_moves(g)) ?? "").won
}

## Next is refused before the win and deals the next seed at the same
## level after it; hint is refused after the win.
expect {
    g = deal(9, 2)
    done = play(g, solving_moves(g))
    fresh_next = update(done, 0, "next")
    update(g, 0, "next") == g
    and update(done, 0, "hint") == done
    and fresh_next == deal(10, 2)
    and fresh_next.level == 2
    and !(fresh_next.won)
    and List.is_empty(fresh_next.history)
    and score(fresh_next) == 0
    and Str.contains(view(done), "[Next] deals the next seed")
}

## Snapshot compatibility: a version-1 snapshot written before hints
## existed (no hints field) still restores, a hinted and then undone
## game round-trips with its paid hint, and a hints count below the
## replayed hint moves is rejected.
expect {
    g = deal(5, 1)
    played = update(g, 0, List.first(solving_moves(g)) ?? "")
    quoted = |rows| Str.join_with(List.map(rows, |row| "\"${row}\""), ",")
    old = "{\"version\":1,\"seed\":${g.seed.to_str()},\"level\":\"easy\",\"givens\":[${quoted(grid_rows(g.givens))}],\"history\":[${quoted(played.history)}],\"cells\":[${quoted(grid_rows(played.cells))}],\"mistakes\":0,\"won\":false}"
    hinted = update(g, 0, "hint")
    undone = update(hinted, 0, "undo")
    restore(old) == played
    and restore(snapshot(hinted)) == hinted
    and restore(snapshot(undone)) == undone
    and restore(snapshot({ ..hinted, hints: 0 })) == init(0)
}

## Play to completion through a hint: the hint plus the remaining
## solution digits wins, banks the win bonus, and next starts over.
expect {
    g = deal(6, 1)
    done = play(update(g, 0, "hint"), List.drop_first(solving_moves(g), 1))
    done.won
    and done.hints == 1
    and done.mistakes == 0
    and score(done) > 200
    and Str.contains(records(done), "\"outcome\":\"won\"")
    and Str.contains(records(done), "\"score\":${score(done).to_str()}")
    and Str.contains(view(done), "SOLVED")
    and update(done, 0, "next") == deal(7, 1)
}
