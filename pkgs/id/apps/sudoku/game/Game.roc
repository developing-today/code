import lib.RocJson
import lib.Pointer
import lib.RocList
import lib.RocText
import rng.Rng
import primitives.Cohort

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
    lost : Bool,
    abandoned : Bool,
    hints_total : U64,
    undos_total : U64,
    notice : Str,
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
level_of = |text| if text == "easy" or text == "e" { 1 } else if text == "medium" or text == "m" { 2 } else if text == "hard" or text == "h" { 3 } else { 0 }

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
    ## The default board also starts each offline preview and reload.
    ## Cache only its visible clues. The generator below remains the
    ## reference for this board and handles every other seed and level.
    if seed == 0 and level == 1 {
        solution = solved_grid(seed)
        givens = parse_grid([
            ".2538..74",
            ".7.5...9.",
            "..314..26",
            "1..9..7.3",
            "5..7.426.",
            "3.7..69.5",
            ".5.49...7",
            "93.67.85.",
            "7......3.",
        ])
        fresh(seed, level, solution, givens)
    } else {
        generate_deal(seed, level)
    }
}

generate_deal : U64, U64 -> Model
generate_deal = |seed, level| {
    solution = solved_grid(seed)
    order = shuffle(RocList.range(0, 81), Rng.step(U64.bitwise_xor(seed, 6364136223846793005)))
    fresh(seed, level, solution, carve(solution, order.items, clue_target(level)))
}

expect deal(0, 1) == generate_deal(0, 1)
expect restore(snapshot(init(0))) == init(0)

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
        lost: Bool.False,
        abandoned: Bool.False,
        hints_total: 0,
        undos_total: 0,
        notice: "New ${level_name(level)} puzzle, seed ${seed.to_str()}: select a cell, then type a digit.",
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

popcount_acc : U64, U64 -> U64
popcount_acc = |mask, n| if mask == 0 { n } else { popcount_acc(U64.bitwise_and(mask, mask - 1), n + 1) }

popcount : U64 -> U64
popcount = |mask| popcount_acc(mask, 0)

digit_list : List(U64)
digit_list = [1, 2, 3, 4, 5, 6, 7, 8, 9]

all_cells : List(U64)
all_cells = RocList.range(0, 81)

## True if any row, column or 3x3 box contains a duplicate nonzero digit.
has_conflict_at : List(U64), Masks, U64 -> Bool
has_conflict_at = |grid, m, i| {
    if i >= 81 {
        Bool.False
    } else {
        v = List.get(grid, i) ?? 0
        if v == 0 {
            has_conflict_at(grid, m, i + 1)
        } else {
            b = bit(v)
            r = i / 9
            c = i % 9
            bx = box_of(i)
            rm = List.get(m.rows, r) ?? 0
            cm = List.get(m.cols, c) ?? 0
            bm = List.get(m.boxes, bx) ?? 0
            if U64.bitwise_and(rm, b) != 0 or U64.bitwise_and(cm, b) != 0 or U64.bitwise_and(bm, b) != 0 {
                Bool.True
            } else {
                next_m = {
                    rows: RocList.replace_at(m.rows, r, U64.bitwise_or(rm, b)),
                    cols: RocList.replace_at(m.cols, c, U64.bitwise_or(cm, b)),
                    boxes: RocList.replace_at(m.boxes, bx, U64.bitwise_or(bm, b)),
                }
                has_conflict_at(grid, next_m, i + 1)
            }
        }
    }
}

has_conflict : List(U64) -> Bool
has_conflict = |grid| has_conflict_at(grid, { rows: List.repeat(0, 9), cols: List.repeat(0, 9), boxes: List.repeat(0, 9) }, 0)

## How many solutions the grid has, counting no further than `cap`.
## Backtracking on the empty cell with the fewest candidates. A grid whose
## digits already clash has none; checking that first keeps the search from
## exhausting every completion before the final check could reject it.
count_solutions : List(U64), U64 -> U64
count_solutions = |grid, cap| if !has_conflict(grid) { count_with(grid, used_masks(grid), cap) } else { 0 }

Masks : { rows : List(U64), cols : List(U64), boxes : List(U64) }

with_digit : Masks, U64, U64 -> Masks
with_digit = |m, i, d| {
    b = bit(d)
    or_at = |list, k| RocList.replace_at(list, k, U64.bitwise_or(List.get(list, k) ?? 0, b))
    { rows: or_at(m.rows, i / 9), cols: or_at(m.cols, i % 9), boxes: or_at(m.boxes, box_of(i)) }
}

BestCell : { idx : U64, cand : U64, n : U64 }

find_best : List(U64), Masks, U64, BestCell -> BestCell
find_best = |grid, m, i, acc| {
    if i >= 81 or acc.n <= 1 {
        acc
    } else if (List.get(grid, i) ?? 0) != 0 {
        find_best(grid, m, i + 1, acc)
    } else {
        cand = candidates_at(m, i)
        k = popcount(cand)
        next = if k < acc.n { { idx: i, cand, n: k } } else { acc }
        find_best(grid, m, i + 1, next)
    }
}

count_with : List(U64), Masks, U64 -> U64
count_with = |grid, m, cap| {
    best = find_best(grid, m, 0, { idx: no_cell, cand: 0, n: 10 })
    if best.idx == no_cell {
        1
    } else if best.n == 0 {
        0
    } else {
        count_branch(grid, m, best.idx, best.cand, 1, cap, 0)
    }
}

count_branch : List(U64), Masks, U64, U64, U64, U64, U64 -> U64
count_branch = |grid, m, idx, cand, d, cap, total| {
    if d > 9 or total >= cap {
        total
    } else if U64.bitwise_and(cand, bit(d)) == 0 {
        count_branch(grid, m, idx, cand, d + 1, cap, total)
    } else {
        found = count_with(RocList.replace_at(grid, idx, d), with_digit(m, idx, d), cap - total)
        count_branch(grid, m, idx, cand, d + 1, cap, total + found)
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
conflicts = |cells| List.keep_if(all_cells, |i| conflicted(cells, i))

## Every cell filled and no unit repeats a digit.
grid_valid : List(U64) -> Bool
grid_valid = |cells| List.all(cells, |v| v >= 1 and v <= 9) and !has_conflict(cells)

## ---- moves -----------------------------------------------------------------------

hint_cap : U64
hint_cap = 5

undo_cap : U64
undo_cap = 3

mistake_limit : U64
mistake_limit = 3

reject_with : Model, Str -> Model
reject_with = |model, msg| { ..model, notice: msg }

finished : Model -> Bool
finished = |model| model.won or model.lost or model.abandoned

help_text : Str
help_text = "Commands: select|clear <row> <col>, place|note <row> <col> <1-9> (aliases put/pencil/erase/pick), 1-9 places on the selected cell, 0 or . clears it, n<1-9> toggles a note, hint (-150 pts, max 5), undo (-25 pts, max 3, never refunds hints/mistakes), reset replays this deal, next deals again after a win/loss/quit (a win raises the level), new <seed> [easy|medium|hard], quit abandons, help. Case and [brackets] do not matter."

## Lowercase, drop brackets, and collapse whitespace, so "[HINT]",
## "  Hint " and "hint" are the same command and button labels work
## exactly as typed in the text box / terminal.
normalize_cmd : Str -> Str
normalize_cmd = |raw| {
    bytes = List.keep_if(Str.to_utf8(raw), |b| b != 91 and b != 93)
    lowered = List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    collapsed = List.fold(lowered, { out: [], gap: Bool.True }, |acc, b|
        if b == 32 or b == 9 or b == 10 or b == 13 {
            { out: acc.out, gap: Bool.True }
        } else if acc.gap and !List.is_empty(acc.out) {
            { out: List.append(List.append(acc.out, 32), b), gap: Bool.False }
        } else {
            { out: List.append(acc.out, b), gap: Bool.False }
        })
    Str.from_utf8(collapsed.out) ?? ""
}

alias_of : Str -> Str
alias_of = |word|
    if word == "h" { "hint" }
    else if word == "u" { "undo" }
    else if word == "q" or word == "abandon" or word == "giveup" or word == "give-up" { "quit" }
    else if word == "put" or word == "set" { "place" }
    else if word == "pencil" or word == "mark" { "note" }
    else if word == "erase" or word == "delete" { "clear" }
    else if word == "pick" { "select" }
    else if word == "restart" { "reset" }
    else if word == "?" { "help" }
    else { word }

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") {
        update_pointer(model, raw)
    } else {
        cmd = normalize_cmd(raw)
        args = if cmd == "" { [] } else { Str.split_on(cmd, " ") }
        head = alias_of(List.get(args, 0) ?? "")
        n = List.len(args)
        if head == "difficulty" and n == 2 {
            raw_d = List.get(args, 1) ?? ""
            match Cohort.parse_difficulty(raw_d) {
                Ok(d) => {
                    lvl = if d == "easy" { 1 } else if d == "hard" or d == "insane" or d == "expert" { 3 } else { 2 }
                    update(model, 0, "new ${model.seed.to_str()} ${level_name(lvl)}")
                }
                Err(_) => reject_with(model, "difficulty expects easy, normal, or hard")
            }
        } else if head == "" {
            reject_with(model, "Empty input: type help for commands, or press a button below.")
        } else if head == "help" {
            if n == 1 { reject_with(model, help_text) } else { reject_with(model, "help takes no arguments - type just: help") }
        } else if head == "hint" {
            if n != 1 {
                reject_with(model, "hint takes no arguments - type just: hint (-150 pts, max ${hint_cap.to_str()} per puzzle).")
            } else if finished(model) {
                reject_with(model, "This puzzle is finished - no hints; type next for a new deal or reset to replay.")
            } else if model.hints_total >= hint_cap {
                reject_with(model, "Hint cap reached (${hint_cap.to_str()} per puzzle) - no hint given and nothing charged.")
            } else if !List.any(RocList.range(0, 81), |i| (List.get(model.givens, i) ?? 0) == 0 and (List.get(model.cells, i) ?? 0) != (List.get(model.solution, i) ?? 0)) {
                reject_with(model, "Every cell already holds its digit - no hint needed and nothing charged.")
            } else {
                apply_move(model, "hint")
            }
        } else if head == "undo" {
            if n != 1 { reject_with(model, "undo takes no arguments - type just: undo (-25 pts, max ${undo_cap.to_str()}).") } else { undo_move(model) }
        } else if head == "next" {
            if n != 1 {
                reject_with(model, "next takes no arguments - type just: next")
            } else if model.won {
                level = if model.level >= 3 { 3 } else { model.level + 1 }
                { ..deal(model.seed + 1, level), notice: "Solved! Next puzzle: ${level_name(level)}, seed ${(model.seed + 1).to_str()}." }
            } else if model.lost or model.abandoned {
                { ..deal(model.seed + 1, model.level), notice: "Next puzzle: ${level_name(model.level)}, seed ${(model.seed + 1).to_str()}." }
            } else {
                reject_with(model, "next only deals after a win, loss or quit - finish this puzzle first, or quit to abandon it.")
            }
        } else if head == "reset" {
            if n != 1 {
                reject_with(model, "reset takes no arguments - type just: reset")
            } else if List.is_empty(model.history) and !finished(model) and model.hints_total == 0 and model.undos_total == 0 {
                reject_with(model, "Already a fresh ${level_name(model.level)} puzzle (seed ${model.seed.to_str()}) - nothing to reset.")
            } else {
                { ..fresh(model.seed, model.level, model.solution, model.givens), notice: "Reset: same ${level_name(model.level)} deal, seed ${model.seed.to_str()}, fresh grid." }
            }
        } else if head == "quit" {
            if n != 1 {
                reject_with(model, "quit takes no arguments - type just: quit")
            } else if finished(model) {
                reject_with(model, "This puzzle is already finished - type next for a new deal or reset to replay.")
            } else {
                { ..model, abandoned: Bool.True, lost: Bool.True, notice: "Abandoned at ${List.len(model.history).to_str()} moves, score ${score(model).to_str()}. Type next for a new deal or reset to replay this one." }
            }
        } else if head == "new" {
            if n == 2 or n == 3 {
                new_game(model, List.get(args, 1) ?? "", List.get(args, 2) ?? "easy")
            } else {
                reject_with(model, "Usage: new <seed> [easy|medium|hard] - e.g. new 42 hard.")
            }
        } else if head == "select" or head == "clear" or head == "place" or head == "note" {
            cell_command(model, head, args)
        } else if n == 1 {
            shorthand(model, head)
        } else {
            reject_with(model, "Unknown command \"${head}\" - type help for the command list.")
        }
    }
}

new_game : Model, Str, Str -> Model
new_game = |model, seed_text, level_text| match U64.from_str(seed_text) {
    Ok(seed) => {
        level = level_of(level_text)
        if level == 0 {
            reject_with(model, "Unknown level \"${level_text}\" - use easy, medium or hard: new <seed> [easy|medium|hard].")
        } else {
            { ..deal(seed, level), notice: "New ${level_name(level)} puzzle, seed ${seed.to_str()}." }
        }
    }
    Err(_) => reject_with(model, "Seed \"${seed_text}\" is not a whole number - usage: new <seed> [easy|medium|hard].")
}

## select/clear/place/note with a specific explanation for every refusal.
cell_command : Model, Str, List(Str) -> Model
cell_command = |model, head, args| {
    want = if head == "place" or head == "note" { 4 } else { 3 }
    usage = if want == 4 { "${head} <row> <col> <1-9>" } else { "${head} <row> <col>" }
    r = coord(List.get(args, 1) ?? "")
    c = coord(List.get(args, 2) ?? "")
    i = r * 9 + c
    given = r < 9 and c < 9 and (List.get(model.givens, i) ?? 0) != 0
    current = List.get(model.cells, i) ?? 0
    d_text = List.get(args, 3) ?? ""
    if List.len(args) != want {
        reject_with(model, "Usage: ${usage} (rows and columns are 1-9) - nothing changed.")
    } else if finished(model) and head != "select" {
        reject_with(model, "This puzzle is finished - no more moves; type next for a new deal or reset to replay.")
    } else if r >= 9 or c >= 9 {
        reject_with(model, "Row and column must be whole numbers 1-9 - usage: ${usage}.")
    } else if want == 4 and !is_digit_text(d_text) {
        reject_with(model, "Digit must be 1-9 - usage: ${usage}.")
    } else if head == "select" {
        if i == model.selected {
            reject_with(model, "Row ${(r + 1).to_str()} col ${(c + 1).to_str()} is already selected.")
        } else if finished(model) {
            { ..model, selected: i, notice: "Selected row ${(r + 1).to_str()} col ${(c + 1).to_str()} (puzzle finished - next or reset to play again)." }
        } else {
            apply_move(model, "select ${(r + 1).to_str()} ${(c + 1).to_str()}")
        }
    } else if given {
        reject_with(model, "Row ${(r + 1).to_str()} col ${(c + 1).to_str()} is a given clue - it cannot be changed.")
    } else if head == "place" and current.to_str() == d_text {
        reject_with(model, "Row ${(r + 1).to_str()} col ${(c + 1).to_str()} already holds ${d_text} - nothing changed.")
    } else if head == "note" and current != 0 {
        reject_with(model, "Row ${(r + 1).to_str()} col ${(c + 1).to_str()} already holds ${current.to_str()} - clear it before adding notes.")
    } else if head == "clear" and current == 0 and (List.get(model.notes, i) ?? 0) == 0 {
        reject_with(model, "Row ${(r + 1).to_str()} col ${(c + 1).to_str()} is already empty - nothing to clear.")
    } else {
        apply_move(model, Str.join_with(List.concat([head], List.drop_first(args, 1)), " "))
    }
}

## One-word moves on the selected cell: a digit places it, 0 or . clears
## it, and n followed by a digit toggles that pencil candidate.
shorthand : Model, Str -> Model
shorthand = |model, word| {
    bytes = Str.to_utf8(word)
    is_shorthand = word == "0" or word == "." or is_digit_text(word) or (List.len(bytes) == 2 and (List.first(bytes) ?? 0) == 110)
    if !is_shorthand {
        reject_with(model, "Unknown command \"${word}\" - type help for the command list.")
    } else if finished(model) {
        reject_with(model, "This puzzle is finished - no more moves; type next for a new deal or reset to replay.")
    } else if model.selected == no_cell {
        reject_with(model, "No cell selected yet - select <row> <col> first, then type a digit, 0 to clear, or n<1-9> for a note.")
    } else {
        spot = "${(model.selected / 9 + 1).to_str()} ${(model.selected % 9 + 1).to_str()}"
        if word == "0" or word == "." {
            cell_command(model, "clear", ["clear", (model.selected / 9 + 1).to_str(), (model.selected % 9 + 1).to_str()])
        } else if is_digit_text(word) {
            cell_command(model, "place", ["place", (model.selected / 9 + 1).to_str(), (model.selected % 9 + 1).to_str(), word])
        } else {
            rest = Str.from_utf8(List.drop_first(bytes, 1)) ?? ""
            if is_digit_text(rest) {
                cell_command(model, "note", ["note", (model.selected / 9 + 1).to_str(), (model.selected % 9 + 1).to_str(), rest])
            } else {
                reject_with(model, "Notes are n<1-9> on the selected cell (row ${spot}) - e.g. n4.")
            }
        }
    }
}

is_digit_text : Str -> Bool
is_digit_text = |text| match U64.from_str(text) {
    Ok(d) => d >= 1 and d <= 9 and List.len(Str.to_utf8(text)) == 1
    Err(_) => Bool.False
}

## Apply one canonical move and record it, explaining the outcome.
## `enforce` is off only when replaying a saved/undone history, so a
## legacy save with more hints or mistakes than today's caps still
## restores instead of being thrown away.
apply_move : Model, Str -> Model
apply_move = |model, move| apply_move_inner(model, move, Bool.True)

apply_move_inner : Model, Str, Bool -> Model
apply_move_inner = |model, move, enforce| {
    if enforce and finished(model) {
        reject_with(model, "This puzzle is finished - no more moves; type next for a new deal or reset to replay.")
    } else if enforce and move == "hint" and model.hints_total >= hint_cap {
        reject_with(model, "Hint cap reached (${hint_cap.to_str()} per puzzle) - no hint given and nothing charged.")
    } else {
        match next_state(model, move) {
            Ok(next) => {
                hints_total = if move == "hint" { model.hints_total + 1 } else { model.hints_total }
                lost = !next.won and next.mistakes >= mistake_limit
                base = move_notice(model, next, move)
                notice =
                    if next.won { "${base} SOLVED - grade ${grade({ ..next, hints_total })}; type next for a harder deal or reset to replay." }
                    else if lost { "${base} GAME OVER: ${mistake_limit.to_str()} mistakes. Type next for a new deal or reset to replay." }
                    else { base }
                { ..next, history: List.append(model.history, move), hints_total, lost, notice }
            }
            Err(_) => reject_with(model, "That move is not legal here - type help for the command list.")
        }
    }
}

move_notice : Model, Model, Str -> Str
move_notice = |before, after, move| {
    args = Str.split_on(move, " ")
    head = List.get(args, 0) ?? ""
    if head == "hint" {
        "Hint (-150 pts, ${(before.hints_total + 1).to_str()}/${hint_cap.to_str()} used): filled row ${(after.selected / 9 + 1).to_str()} col ${(after.selected % 9 + 1).to_str()}."
    } else if head == "place" {
        spot = "row ${List.get(args, 1) ?? ""} col ${List.get(args, 2) ?? ""}"
        if after.mistakes > before.mistakes {
            "Mistake ${after.mistakes.to_str()}/${mistake_limit.to_str()}: ${List.get(args, 3) ?? ""} at ${spot} repeats in its row, column or box (-25 pts)."
        } else {
            "Placed ${List.get(args, 3) ?? ""} at ${spot}."
        }
    } else if head == "select" {
        "Selected row ${List.get(args, 1) ?? ""} col ${List.get(args, 2) ?? ""}."
    } else if head == "note" {
        "Toggled note ${List.get(args, 3) ?? ""} at row ${List.get(args, 1) ?? ""} col ${List.get(args, 2) ?? ""}."
    } else if head == "clear" {
        "Cleared row ${List.get(args, 1) ?? ""} col ${List.get(args, 2) ?? ""}."
    } else {
        "Move recorded."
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
hints_used = |model| model.hints_total

## Live arcade score from the player's grid only: own filled cells pay,
## conflicts, mistakes and hints cost, solving pays a bonus.
score : Model -> I64
score = |model| {
    own = List.count_if(RocList.range(0, 81), |i| (List.get(model.givens, i) ?? 0) == 0 and (List.get(model.cells, i) ?? 0) != 0)
    bonus = if model.won { 500 } else { 0 }
    (own * 10).to_i64_wrap() - (List.len(conflicts(model.cells)) * 50).to_i64_wrap() - (model.mistakes * 25).to_i64_wrap() - (hints_used(model) * 150).to_i64_wrap() - (model.undos_total * 25).to_i64_wrap() + bonus
}

grade : Model -> Str
grade = |model| if hints_used(model) == 0 and model.mistakes == 0 { "S" } else if hints_used(model) <= 2 and model.mistakes <= 1 { "A" } else if hints_used(model) <= 5 { "B" } else { "C" }

## Undo by replaying the history without its last move; the truncated
## history is what snapshot saves, so restore agrees.
undo_move : Model -> Model
undo_move = |model|
    if finished(model) {
        reject_with(model, "This puzzle is finished - undo cannot take back a win, loss or quit; type next or reset.")
    } else if List.is_empty(model.history) {
        reject_with(model, "Nothing to undo yet.")
    } else if model.undos_total >= undo_cap {
        reject_with(model, "Undo cap reached (${undo_cap.to_str()} per puzzle) - nothing undone and nothing charged.")
    } else {
        start = fresh(model.seed, model.level, model.solution, model.givens)
        replayed = List.fold(List.drop_last(model.history, 1), start, |acc, move| apply_move_inner(acc, move, Bool.False))
        mistakes = if replayed.mistakes > model.mistakes { replayed.mistakes } else { model.mistakes }
        { ..replayed, mistakes, hints_total: model.hints_total, undos_total: model.undos_total + 1, lost: Bool.False, abandoned: Bool.False, notice: "Undid the last move (-25 pts, ${(model.undos_total + 1).to_str()}/${undo_cap.to_str()} undos; hints and mistakes are not refunded)." }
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
        if !tap.release or !tap.is_click {
            model
        } else if button != "primary" and button != "secondary" {
            reject_with(model, "Only a primary click (select) or secondary click (clear) works on the grid.")
        } else if tap.x >= 9 or tap.y >= 9 {
            reject_with(model, "That click missed the 9x9 grid - rows and columns are 1-9.")
        } else if finished(model) and button == "secondary" {
            reject_with(model, "This puzzle is finished - no more moves; type next for a new deal or reset to replay.")
        } else {
            if button == "primary" { cell_command(model, "select", ["select", (tap.y + 1).to_str(), (tap.x + 1).to_str()]) } else { cell_command(model, "clear", ["clear", (tap.y + 1).to_str(), (tap.x + 1).to_str()]) }
        }
    }
    Err(_) => reject_with(model, "Unrecognised input - type help for the command list.")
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
            "SOLVED in ${List.len(model.history).to_str()} moves with ${model.mistakes.to_str()} mistakes - score ${score(model).to_str()} grade ${grade(model)} - next deals a harder puzzle"
        } else if model.abandoned {
            "ABANDONED after ${List.len(model.history).to_str()} moves - score ${score(model).to_str()} grade ${grade(model)} - next deals again, reset replays"
        } else if model.lost {
            "GAME OVER: ${mistake_limit.to_str()} mistakes in ${List.len(model.history).to_str()} moves - score ${score(model).to_str()} grade ${grade(model)} - next deals again, reset replays"
        } else {
            "Filled ${filled.to_str()}/81 - mistakes ${model.mistakes.to_str()}/${mistake_limit.to_str()} - hints ${model.hints_total.to_str()}/${hint_cap.to_str()} - undos ${model.undos_total.to_str()}/${undo_cap.to_str()} - moves ${List.len(model.history).to_str()} - score ${score(model).to_str()} grade ${grade(model)}"
        }
    goal =
        if model.won {
            "GOAL: solved - next raises the level (hard stays hard), reset replays this deal."
        } else if finished(model) {
            "GOAL: puzzle over - next deals a fresh ${level_name(model.level)} puzzle, reset replays this deal."
        } else {
            "GOAL: fill every cell so each row, column and 3x3 box holds 1-9 once - ${(81 - filled).to_str()} cells left, solving pays +500."
        }
    danger =
        if finished(model) {
            "DANGER: round over - no further moves score; next or reset to play again."
        } else {
            "DANGER: ${model.mistakes.to_str()}/${mistake_limit.to_str()} mistakes - the ${mistake_limit.to_str()}rd repeated digit loses the puzzle; ${List.len(bad).to_str()} cells currently clash (!). Hints -150 (max ${hint_cap.to_str()}), undo -25 (max ${undo_cap.to_str()}, no refunds)."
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
    help = "select|clear <row> <col>, place|note <row> <col> <1-9>, 1-9 or 0 or n<1-9> on the selected cell, hint (-150, max ${hint_cap.to_str()}), undo (-25, max ${undo_cap.to_str()}), next after a win/loss/quit, reset, quit, new <seed> [easy|medium|hard], help"
    Str.join_with(List.concat(List.concat([title, header], lines), List.concat([status, goal, danger, selected_line, "NOTICE: ${model.notice}", help], buttons_lines(model))), "\n")
}

## Declared verbatim button rows for the default-controls deck: every
## label is exactly a command the text box / terminal accepts, and only
## currently valid actions are declared.
buttons_lines : Model -> List(Str)
buttons_lines = |model| {
    if finished(model) {
        ["Buttons: [next] [reset] [help]"]
    } else {
        target = first_where(RocList.range(0, 81), 81, |i| (List.get(model.givens, i) ?? 0) == 0 and ((List.get(model.cells, i) ?? 0) == 0 or List.contains(conflicts(model.cells), i)))
        select_part = if target < 81 and target != model.selected { ["[select ${(target / 9 + 1).to_str()} ${(target % 9 + 1).to_str()}]"] } else { [] }
        sel_given = model.selected < 81 and (List.get(model.givens, model.selected) ?? 0) != 0
        sel_current = if model.selected < 81 { List.get(model.cells, model.selected) ?? 0 } else { 0 }
        digit_parts =
            if model.selected < 81 and !sel_given {
                List.map(List.keep_if(digit_list, |d| d != sel_current), |d| "[${d.to_str()}]")
            } else {
                []
            }
        clear_part = if model.selected < 81 and !sel_given and (sel_current != 0 or (List.get(model.notes, model.selected) ?? 0) != 0) { ["[0]"] } else { [] }
        hint_part = if model.hints_total < hint_cap and List.any(RocList.range(0, 81), |i| (List.get(model.givens, i) ?? 0) == 0 and (List.get(model.cells, i) ?? 0) != (List.get(model.solution, i) ?? 0)) { ["[hint]"] } else { [] }
        undo_part = if !List.is_empty(model.history) and model.undos_total < undo_cap { ["[undo]"] } else { [] }
        reset_part = if !List.is_empty(model.history) { ["[reset]"] } else { [] }
        main = List.concat(List.concat(List.concat(List.concat(List.concat(select_part, digit_parts), clear_part), hint_part), undo_part), List.concat(reset_part, ["[quit]", "[help]"]))
        note_row =
            if model.selected < 81 and !sel_given and sel_current == 0 {
                ["Buttons: ${Str.join_with(List.map(digit_list, |d| "[n${d.to_str()}]"), " ")}"]
            } else {
                []
            }
        List.concat(["Buttons: ${Str.join_with(main, " ")}"], note_row)
    }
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
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.level == 1 { "easy" } else if m.level >= 3 { "hard" } else { "normal" }))

id_raw_records : Model -> Str
id_raw_records = |model| RocJson.encode_or(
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
        { key: "lost", value: RocJson.Bool(model.lost) },
        { key: "abandoned", value: RocJson.Bool(model.abandoned) },
        { key: "undos", value: RocJson.Number(model.undos_total.to_str()) },
        { key: "grade", value: RocJson.String(grade(model)) },
        { key: "notice", value: RocJson.String(model.notice) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("sudoku") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "outcome", value: RocJson.String(if model.won { "won" } else if model.abandoned { "abandoned" } else if model.lost { "lost" } else { "in_progress" }) },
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
        { key: "lost", value: RocJson.Bool(model.lost) },
        { key: "abandoned", value: RocJson.Bool(model.abandoned) },
        { key: "hints_total", value: RocJson.Number(model.hints_total.to_str()) },
        { key: "undos_total", value: RocJson.Number(model.undos_total.to_str()) },
        { key: "notice", value: RocJson.String(model.notice) },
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
            dealt = deal(seed, level)
            givens = parse_grid(RocJson.get_strings_or(doc, "givens", []))
            clues_fit = givens == dealt.givens
            base = fresh(seed, level, dealt.solution, dealt.givens)
            replayed = List.fold(RocJson.get_strings_or(doc, "history", []), { model: base, ok: Bool.True }, |acc, move| {
                next = apply_move_inner(acc.model, move, Bool.False)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            m = replayed.model
            hist_hints = List.count_if(m.history, |move| move == "hint")
            hint_ceiling = if hist_hints > hint_cap { hist_hints } else { hint_cap }
            saved_hints = if RocJson.has_number_u64(doc, "hints_total") { RocJson.get_number_u64_or(doc, "hints_total", hist_hints) } else { hist_hints }
            hints_total = if saved_hints < hist_hints { hist_hints } else if saved_hints > hint_ceiling { hint_ceiling } else { saved_hints }
            saved_undos = if RocJson.has_number_u64(doc, "undos_total") { RocJson.get_number_u64_or(doc, "undos_total", 0) } else { 0 }
            undos_total = if saved_undos > undo_cap { undo_cap } else { saved_undos }
            saved_mistakes = RocJson.get_number_u64_or(doc, "mistakes", 0)
            mistake_ceiling = m.mistakes + undos_total
            mistakes = if saved_mistakes < m.mistakes { m.mistakes } else if saved_mistakes > mistake_ceiling { mistake_ceiling } else { saved_mistakes }
            abandoned = !m.won and RocJson.get_bool_or(doc, "abandoned", Bool.False)
            lost = !m.won and (abandoned or mistakes >= mistake_limit)
            saved_notice = RocJson.get_string_or(doc, "notice", "")
            notice = if saved_notice == "" or List.len(Str.to_utf8(saved_notice)) > 1024 { m.notice } else { saved_notice }
            consistent = clues_fit and replayed.ok and RocJson.get_strings_or(doc, "cells", []) == grid_rows(m.cells) and RocJson.has_number_u64(doc, "mistakes")
            if consistent {
                { ..m, mistakes, hints_total, undos_total, abandoned, lost, notice }
            } else {
                init(0)
            }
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

## Same game ignoring the explanatory notice line.
same_board : Model, Model -> Bool
same_board = |a, b| { ..a, notice: "" } == { ..b, notice: "" }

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
        |bad| same_board(update(g, 0, bad), g) and Str.contains(view(update(g, 0, bad)), "NOTICE:"),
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
    and same_board(update(a, 0, "select ${spot}"), a)
}
expect {
    g = deal(1, 1)
    e = first_empty(g)
    a = update(g, 0, Pointer.click("primary", e.c - 1, e.r - 1))
    b = update(a, 0, "place ${e.r.to_str()} ${e.c.to_str()} 3")
    c = update(b, 0, Pointer.click("secondary", e.c - 1, e.r - 1))
    a.selected == e.i and (List.get(c.cells, e.i) ?? 9) == 0 and same_board(update(g, 0, Pointer.click("middle", 0, 0)), g) and same_board(update(g, 0, Pointer.click("primary", 9, 0)), g) and Str.contains(view(update(g, 0, Pointer.click("primary", 9, 0))), "NOTICE: That click missed")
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
    done.won and done.mistakes == 0 and !(play(g, List.drop_last(moves, 1)).won) and same_board(update(done, 0, "clear 1 1"), done) and same_board(update(done, 0, "hint"), done)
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
    restore(snapshot({ ..g, won: Bool.True })) == g and restore(snapshot({ ..g, mistakes: 3 })) == g
}
expect {
    g = deal(2, 1)
    same_board(update(update(g, 0, "select 1 1"), 0, "reset"), g) and same_board(update(g, 0, "new 4 medium"), deal(4, 2)) and same_board(update(g, 0, "[NEW 2]"), g) and update(update(g, 0, "select 1 1"), 0, "reset").seed == g.seed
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
    (List.get(hinted.cells, e.i) ?? 0) == (List.get(g.solution, e.i) ?? 0) and hints_used(hinted) == 1 and score(hinted) == -140 and update(hinted, 0, "undo").cells == g.cells and update(hinted, 0, "undo").hints_total == 1 and update(hinted, 0, "undo").undos_total == 1 and score(update(hinted, 0, "undo")) == -175 and same_board(update(g, 0, "next"), g) and Str.contains(view(g), "Buttons: [select ") and Str.contains(view(g), "[hint]") and !Str.contains(view(g), "[next]") and restore(snapshot(hinted)) == hinted
}
expect {
    g = init(0)
    done = play(g, solving_moves(g))
    nxt = update(done, 0, "next")
    done.won and score(done) > 500 and grade(done) == "S" and nxt.seed == 1 and nxt.level == 2 and !nxt.won and Str.contains(view(done), "Buttons: [next] [reset] [help]")
}

## Arcade pass 2: three repeated-digit mistakes lose the puzzle; a
## finished round takes no moves, hints or undo, and next/reset work.
expect {
    g = deal(2, 1)
    e = first_empty(g)
    row_cell = first_where(RocList.range(0, 9), 0, |k| (List.get(g.givens, (e.r - 1) * 9 + k) ?? 0) != 0)
    row_digit = List.get(g.givens, (e.r - 1) * 9 + row_cell) ?? 0
    bad = "place ${e.r.to_str()} ${e.c.to_str()} ${row_digit.to_str()}"
    clear = "clear ${e.r.to_str()} ${e.c.to_str()}"
    lost_game = play(g, [bad, clear, bad, clear, bad])
    lost_game.lost and !lost_game.won and lost_game.mistakes == 3
    and Str.contains(view(lost_game), "GAME OVER")
    and Str.contains(records(lost_game), "\"outcome\":\"lost\"")
    and same_board(update(lost_game, 0, clear), lost_game)
    and same_board(update(lost_game, 0, "hint"), lost_game)
    and same_board(update(lost_game, 0, "undo"), lost_game)
    and update(lost_game, 0, "next").seed == 3 and update(lost_game, 0, "next").level == 1
    and same_board(update(lost_game, 0, "reset"), g)
}

## Button labels for the first empty cell: select, digit and note rows.
expect {
    g = init(0)
    e = first_empty(g)
    selected = update(g, 0, "[select ${e.r.to_str()} ${e.c.to_str()}]")
    Str.contains(view(g), "[select ${e.r.to_str()} ${e.c.to_str()}]")
    and Str.contains(view(selected), "[${(List.get(g.solution, e.i) ?? 0).to_str()}]")
    and Str.contains(view(selected), "Buttons: [n1] [n2]")
}

## Button-only win: press only declared button labels (bracketed, as the
## deck sends them) - select the first still-empty cell, then its digit.
## (first_empty keys off the givens, so the fold must look at cells.)
expect {
    g = init(0)
    done = List.fold(RocList.range(0, 81), g, |m, _k|
        if m.won {
            m
        } else {
            i = first_where(RocList.range(0, 81), 81, |k| (List.get(m.givens, k) ?? 0) == 0 and (List.get(m.cells, k) ?? 0) == 0)
            d = List.get(m.solution, i) ?? 0
            update(update(m, 0, "[SELECT ${(i / 9 + 1).to_str()} ${(i % 9 + 1).to_str()}]"), 0, "[${d.to_str()}]")
        })
    done.won and done.mistakes == 0 and done.hints_total == 0
}

## Hints are capped and paid even from a zero score; undo never refunds.
expect {
    g = init(0)
    hinted5 = play(g, ["hint", "hint", "hint", "hint", "hint"])
    sixth = update(hinted5, 0, "[HINT]")
    hinted5.hints_total == 5 and score(hinted5) == -700
    and same_board(sixth, hinted5) and Str.contains(view(sixth), "Hint cap reached")
    and !Str.contains(view(hinted5), "[hint]")
}

## Undo is capped at 3 and charged; the 4th explains itself.
expect {
    g = deal(1, 1)
    e = first_empty(g)
    spot = "${e.r.to_str()} ${e.c.to_str()}"
    played = play(g, ["select ${spot}", "note ${spot} 1", "note ${spot} 2", "note ${spot} 3"])
    undone3 = play(played, ["undo", "undo", "undo"])
    fourth = update(undone3, 0, "undo")
    undone3.undos_total == 3 and same_board(fourth, undone3)
    and Str.contains(view(fourth), "Undo cap reached")
    and same_board(update(g, 0, "undo"), g)
}

## Aliases, case/bracket insensitivity, extra-argument and unknown
## command notices; quit is recorded and final.
expect {
    g = deal(3, 1)
    e = first_empty(g)
    d = List.get(g.solution, e.i) ?? 0
    placed = update(g, 0, "  [PUT ${e.r.to_str()} ${e.c.to_str()} ${d.to_str()}] ")
    quit_game = update(placed, 0, "Abandon")
    (List.get(placed.cells, e.i) ?? 0) == d
    and same_board(update(g, 0, "hint please"), g)
    and same_board(update(g, 0, "place ${e.r.to_str()} ${e.c.to_str()}"), g)
    and same_board(update(g, 0, "place ${e.r.to_str()} ${e.c.to_str()} ${d.to_str()} extra"), g)
    and same_board(update(g, 0, "dance 1 2"), g)
    and same_board(update(g, 0, ""), g)
    and Str.contains(view(update(g, 0, "hint please")), "NOTICE: hint takes no arguments")
    and quit_game.abandoned and quit_game.lost
    and Str.contains(records(quit_game), "\"outcome\":\"abandoned\"")
    and same_board(update(quit_game, 0, "quit"), quit_game)
    and update(quit_game, 0, "next").seed == 4
    and Str.contains(view(update(g, 0, "help")), "NOTICE: Commands:")
    and same_board(update(g, 0, "new 4 expert"), g)
    and same_board(update(g, 0, "[New 4 HARD]"), deal(4, 3))
}

## GOAL/DANGER/grade lines and state-aware buttons.
expect {
    g = init(0)
    e = first_empty(g)
    moved = update(g, 0, "select ${e.r.to_str()} ${e.c.to_str()}")
    Str.contains(view(g), "GOAL: fill every cell")
    and Str.contains(view(g), "DANGER: 0/3 mistakes")
    and Str.contains(view(g), "grade S")
    and !Str.contains(view(g), "[undo]") and !Str.contains(view(g), "[reset]")
    and Str.contains(view(moved), "[undo]") and Str.contains(view(moved), "[reset]")
    and Str.contains(view(moved), "[quit] [help]")
}

## Legacy snapshot (no additive fields) still restores; forged counters
## are clamped to reachable values and a forged win/loss is re-derived.
expect {
    g = deal(5, 1)
    rows = |grid| Str.join_with(List.map(grid_rows(grid), |row| "\"${row}\""), ",")
    legacy = "{\"version\":1,\"seed\":5,\"level\":\"easy\",\"givens\":[${rows(g.givens)}],\"history\":[],\"cells\":[${rows(g.cells)}],\"mistakes\":0,\"won\":false}"
    hinted = update(g, 0, "hint")
    forged = restore(snapshot({ ..hinted, hints_total: 99, undos_total: 99, mistakes: 99, lost: Bool.True }))
    restore(legacy) == g
    and forged.hints_total == 5 and forged.undos_total == 3 and forged.mistakes == 3 and forged.lost
    and restore(snapshot({ ..g, abandoned: Bool.True })).abandoned
}

## Next escalates easy->medium->hard and hard stays hard; reset keeps
## the seed and level after a quit.
expect {
    hard_done = { ..deal(9, 3), won: Bool.True }
    nxt = update(hard_done, 0, "next")
    g = deal(6, 2)
    quit_game = update(g, 0, "q")
    nxt.seed == 10 and nxt.level == 3
    and same_board(update(quit_game, 0, "restart"), g)
}

# Oracle: Dynamic Cohort reflects live sudoku difficulty (easy/medium/hard) in records() cohort fields.
expect {
    m_easy = update(init(0), 1, "difficulty easy")
    m_norm = update(init(0), 1, "difficulty normal")
    m_hard = update(init(0), 1, "difficulty hard")
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_norm), "\"score_multiplier_pct\":100")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}
