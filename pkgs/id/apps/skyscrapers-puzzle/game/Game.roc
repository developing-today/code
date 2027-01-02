import lib.RocJson
import lib.Pointer
import rng.Rng
import lib.RocList
import midway.HistorySave
import primitives.Cohort

# Skyscrapers: a seeded 5x5 latin square of tower heights. The seed shuffles
# the rows, columns and heights of a cyclic latin square into a hidden
# solution, and each edge clue counts the towers seen from that edge, where a
# tower hides every shorter tower behind it. A solver counts the answers the
# clues allow and gives one more cell wherever a second answer differs, so every
# deal has exactly one answer. The player wins when every row and column holds
# 1 to 5 once and every clue counts right, whatever the hidden solution says.
# Arcade campaign: a move budget and a hint cap shrink as the level rises
# (winning levels up, losing or forfeiting eases), running out of moves loses
# at grade F, and neither the seed nor the puzzle number is ever shown, so the
# deal cannot be regenerated from the view or the records. Reset restarts the
# same puzzle with hints already spent still spent, so hint-then-reset cannot
# farm a clean grade; undo refunds neither moves nor hints.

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
    Retry,
    Help,
    TapOutside,
    Ignore,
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
    lost : Bool,
    level : U64,
    streak : U64,
    wins : U64,
    losses : U64,
    total : I64,
    credited : Bool,
    message : Str,
    history : List(Str),
    difficulty : Str,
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
help_line = "b3 5 places a height, b3 0 or clear b3 empties a cell, note b3 125 toggles pencil marks, select b3 then 5, hint (-150, limited), undo, next (after solving, level up), retry (after losing, level down), new (forfeit while playing), reset (restart this puzzle, hints stay spent)"

intro : Str
intro = "Place heights 1 to 5 once in every row and column so each edge clue counts the towers seen from it."

# --- the puzzle ------------------------------------------------------------------

init : U64 -> Model
init = |seed| puzzle_model(seed, seed)

puzzle_model : U64, U64 -> Model
puzzle_model = |seed, puzzle| {
    made = generate(puzzle)
    { difficulty: "normal",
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
        lost: Bool.False,
        level: 1,
        streak: 0,
        wins: 0,
        losses: 0,
        total: 0,
        credited: Bool.False,
        message: intro,
        history: [],
    }
}

## The next deal in the campaign: same seed and history, campaign counters and
## total carried over, hints and credit reset for the fresh puzzle.
fresh_from : Model, U64, U64 -> Model
fresh_from = |model, puzzle, level| {
    base = puzzle_model(model.seed, puzzle)
    { ..base, level: level, streak: model.streak, wins: model.wins, losses: model.losses, total: model.total, history: model.history }
}

## Restarts the current puzzle at the given level, preserving the setup: the
## deal, the campaign and every hint already spent on it. A lost attempt may
## be settled again; a won attempt replayed for practice earns nothing twice.
restart : Model, U64, Str -> Model
restart = |model, level, message| {
    values = List.map_with_index(model.solution, |d, c| if is_given(model, c) { d } else { 0 })
    credited = if model.lost { Bool.False } else { model.credited }
    { ..model, values: values, notes: List.repeat(0, 25), selected: no_cell, undo: [], moves: 0, won: Bool.False, lost: Bool.False, level: level, credited: credited, message: message }
}

## Nothing spent or marked yet, so resetting would change nothing.
pristine : Model -> Bool
pristine = |model| model.moves == 0 and model.hints == 0 and !model.won and !model.lost and model.selected == no_cell and List.all(model.notes, |n| n == 0)

ease : U64 -> U64
ease = |level| if level > 1 { level - 1 } else { 1 }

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

## Escalation: higher levels allow fewer moves and fewer hints but pay a
## bigger win bonus. Level 1 allows 60 moves and 10 hints; the floors are
## 30 moves (level 7+) and 3 hints (level 8+), so hints alone can never
## solve a puzzle and undo/redo cycles burn the move budget.
moves_allowed : U64 -> U64
moves_allowed = |level| if level >= 7 { 30 } else { 65 - 5 * level }

hints_allowed : U64 -> U64
hints_allowed = |level| if level >= 8 { 3 } else { 11 - level }

win_bonus : U64 -> I64
win_bonus = |level| 500.I64 + (level - 1).to_i64_wrap() * 100

moves_left : Model -> U64
moves_left = |model| if model.moves >= moves_allowed(model.level) { 0 } else { moves_allowed(model.level) - model.moves }

hints_left : Model -> U64
hints_left = |model| if model.hints >= hints_allowed(model.level) { 0 } else { hints_allowed(model.level) - model.hints }

## Live arcade score: 25 per filled non-given cell, -50 per conflict cell,
## -25 per full clue line that counts wrong, -150 per hint, plus the level
## win bonus for solving. Signed, since penalties and hints can take it
## below zero. It is derived from the public grid, the clues and the hint
## count, never the solution. The campaign total only moves once per
## attempt: the puzzle score on a win, a flat -200 on a loss, -100 on a
## forfeit, so filling cells and then losing cannot farm it.
score : Model -> I64
score = |model| {
    open_filled = List.count_if(all_cells, |c| !is_given(model, c) and (List.get(model.values, c) ?? 0) != 0)
    bonus = if model.won { win_bonus(model.level) } else { 0.I64 }
    open_filled.to_i64_wrap() * 25 - conflicts(model.values).to_i64_wrap() * 50 - clues_off(model).to_i64_wrap() * 25 - model.hints.to_i64_wrap() * 150 + bonus
}

## Win grade by hints spent: S none, A up to 2, B up to 5, C beyond that.
## A loss is grade F whatever the grid looks like.
grade : U64 -> Str
grade = |hints| if hints == 0 { "S" } else if hints <= 2 { "A" } else if hints <= 5 { "B" } else { "C" }

outcome_grade : Model -> Str
outcome_grade = |model| if model.lost { "F" } else { grade(model.hints) }

# --- commands --------------------------------------------------------------------

## An accepted command changes the game and joins the history; a refused one
## changes nothing but the message, which says loudly why (ERROR for junk,
## NOTICE for an understood command the rules refuse), and never joins the
## history, so the hash, score and snapshot are exactly as before.
Applied : { next : Model, ok : Bool }

accept : Model -> Applied
accept = |model| { next: model, ok: Bool.True }

refuse : Model, Str -> Applied
refuse = |model, message| { next: { ..model, message: message }, ok: Bool.False }

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d, message: "Difficulty: ${d}" }
            Err(_) => m
        }
    } else {
        { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _player, raw| {
    command = parse_command(raw)
    applied = apply(model, command)
    if applied.ok {
        { ..applied.next, history: List.append(model.history, canonical(model, command)) }
    } else {
        applied.next
    }
}

apply : Model, Command -> Applied
apply = |model, command| match command {
    Reset =>
        if pristine(model) {
            refuse(model, "NOTICE: already at the start of this puzzle; nothing to reset.")
        } else {
            accept(restart(model, model.level, "Restarted this puzzle at level ${model.level.to_str()}; ${model.hints.to_str()} hints spent stay spent."))
        }
    NewPuzzle =>
        if model.won {
            accept({ ..fresh_from(model, Rng.step(model.puzzle), model.level), message: "New puzzle at level ${model.level.to_str()} (next would have levelled up)." })
        } else if model.lost {
            accept({ ..fresh_from(model, Rng.step(model.puzzle), ease(model.level)), message: "New puzzle at level ${ease(model.level).to_str()} (eased after the loss)." })
        } else {
            fresh = fresh_from(model, Rng.step(model.puzzle), ease(model.level))
            accept({ ..fresh, losses: model.losses + 1, streak: 0, total: model.total - 100, message: "Forfeited (-100, streak lost). New puzzle at level ${ease(model.level).to_str()}." })
        }
    Set(cell, digit) => place(model, cell, digit)
    SetSelected(digit) =>
        if model.selected == no_cell {
            refuse(model, "NOTICE: no cell selected; select one first, e.g. select a1, then type the height.")
        } else {
            place(model, model.selected, digit)
        }
    Note(cell, mask) => {
        current = List.get(model.notes, cell) ?? 0
        if model.won or model.lost {
            refuse(model, "NOTICE: this puzzle is over; use the Buttons row (next, retry, reset or new).")
        } else if is_given(model, cell) {
            refuse(model, "NOTICE: ${cell_name(cell)} is a given and cannot take pencil marks.")
        } else if (List.get(model.values, cell) ?? 0) != 0 {
            refuse(model, "NOTICE: ${cell_name(cell)} already holds a height; clear it before pencilling.")
        } else {
            entry = { cell: cell, value: 0, notes: current }
            accept({ ..model, notes: RocList.replace_at(model.notes, cell, U8.bitwise_xor(current, mask)), undo: List.append(model.undo, entry), message: "Pencil marks in ${cell_name(cell)}: ${mask_digits(U8.bitwise_xor(current, mask))}." })
        }
    }
    Select(cell) =>
        if model.won or model.lost {
            refuse(model, "NOTICE: this puzzle is over; use the Buttons row (next, retry, reset or new).")
        } else if cell == model.selected {
            refuse(model, "NOTICE: ${cell_name(cell)} is already selected; type a height 0-5.")
        } else {
            accept({ ..model, selected: cell, message: "Selected ${cell_name(cell)}." })
        }
    UndoLast =>
        if model.won or model.lost {
            refuse(model, "NOTICE: this puzzle is over; undo cannot reopen it. Use the Buttons row.")
        } else {
            match List.last(model.undo) {
                Ok(entry) => {
                    values = RocList.replace_at(model.values, entry.cell, entry.value)
                    notes = RocList.replace_at(model.notes, entry.cell, entry.notes)
                    accept({ ..model, values: values, notes: notes, undo: List.drop_last(model.undo, 1), message: "Undid the last change to ${cell_name(entry.cell)} (moves and hints are not refunded)." })
                }
                Err(_) => refuse(model, "NOTICE: nothing to undo.")
            }
        }
    Hint => hint(model)
    NextPuzzle =>
        if model.won {
            level = model.level + 1
            accept({ ..fresh_from(model, Rng.step(model.puzzle), level), message: "Next puzzle at level ${level.to_str()}: ${moves_allowed(level).to_str()} moves, ${hints_allowed(level).to_str()} hints, win bonus ${win_bonus(level).to_str()}." })
        } else if model.lost {
            refuse(model, "NOTICE: next is for wins; retry eases a level, reset keeps level ${model.level.to_str()}, new deals a fresh puzzle.")
        } else {
            refuse(model, "NOTICE: solve this puzzle first to level up, or new to forfeit it (-100).")
        }
    Retry =>
        if model.lost {
            accept(restart(model, ease(model.level), "Retry at level ${ease(model.level).to_str()}: same puzzle, ${moves_allowed(ease(model.level)).to_str()} moves, ${model.hints.to_str()} hints spent stay spent."))
        } else {
            refuse(model, "NOTICE: retry is only for a lost puzzle; reset restarts this one at level ${model.level.to_str()}.")
        }
    Help => refuse(model, "NOTICE: ${help_line}")
    TapOutside => refuse(model, "NOTICE: that tap is outside the board; tap a cell or type select b3.")
    Ignore => { next: model, ok: Bool.False }
    Invalid => refuse(model, "ERROR: unknown command. Try b3 5, note b3 125, select b3, hint, undo, new, reset, or help.")
}

## Fills the first non-given cell that is empty or wrong with its solution
## height, through the ordinary place path (so it counts a move, can be
## undone and can solve or lose the puzzle), at a cost of 150 score and one
## of the level's limited hints. The hint is spent up front, so a solving
## hint counts toward the grade, and undoing or resetting does not refund it.
hint : Model -> Applied
hint = |model| {
    if model.won or model.lost {
        refuse(model, "NOTICE: this puzzle is over; hints cannot reopen it. Use the Buttons row.")
    } else if model.hints >= hints_allowed(model.level) {
        refuse(model, "NOTICE: no hints left at level ${model.level.to_str()} (${hints_allowed(model.level).to_str()} used); solve it, reset (hints stay spent) or new to forfeit.")
    } else {
        cell = List.fold(all_cells, no_cell, |at, c| if at == no_cell and !is_given(model, c) and (List.get(model.values, c) ?? 0) != (List.get(model.solution, c) ?? 0) { c } else { at })
        if cell == no_cell {
            refuse(model, "NOTICE: every open cell already holds its height; check the conflicts and clues off.")
        } else {
            digit = List.get(model.solution, cell) ?? 0
            placed = place({ ..model, hints: model.hints + 1 }, cell, digit)
            if placed.next.won or placed.next.lost {
                placed
            } else {
                accept({ ..placed.next, message: "Hint: ${cell_name(cell)} is ${digit.to_str()} (-150, ${hints_left(placed.next).to_str()} hints left)." })
            }
        }
    }
}

## Writes a height (or 0 to clear) into a cell. Refused loudly, changing
## nothing but the message, when the puzzle is over, the cell is given or it
## already holds that height. Solving settles the campaign once per attempt;
## spending the last move without solving loses at grade F.
place : Model, U64, U8 -> Applied
place = |model, cell, digit| {
    old = List.get(model.values, cell) ?? 0
    if model.won {
        refuse(model, "NOTICE: already solved; type next to level up, new for the same level, or reset to replay.")
    } else if model.lost {
        refuse(model, "NOTICE: puzzle lost; type retry to ease a level, reset to retry at level ${model.level.to_str()}, or new.")
    } else if is_given(model, cell) {
        refuse(model, "NOTICE: ${cell_name(cell)} is a given and cannot change.")
    } else if old == digit and digit == 0 {
        refuse(model, "NOTICE: ${cell_name(cell)} is already empty.")
    } else if old == digit {
        refuse(model, "NOTICE: ${cell_name(cell)} already holds ${digit.to_str()}.")
    } else {
        values = RocList.replace_at(model.values, cell, digit)
        entry = { cell: cell, value: old, notes: List.get(model.notes, cell) ?? 0 }
        placed = { ..model, values: values, undo: List.append(model.undo, entry), moves: model.moves + 1 }
        if solved(placed) {
            won_model = { ..placed, won: Bool.True }
            settled = if model.credited { won_model } else { { ..won_model, credited: Bool.True, wins: model.wins + 1, streak: model.streak + 1, total: model.total + score(won_model) } }
            accept({ ..settled, message: "Solved in ${placed.moves.to_str()} moves. Grade ${grade(placed.hints)} · Score ${score(won_model).to_str()} · Total ${settled.total.to_str()}. Type next to level up." })
        } else if placed.moves >= moves_allowed(model.level) {
            lost_model = { ..placed, lost: Bool.True }
            settled = if model.credited { lost_model } else { { ..lost_model, credited: Bool.True, losses: model.losses + 1, streak: 0, total: model.total - 200 } }
            accept({ ..settled, message: "Out of moves (${moves_allowed(model.level).to_str()}) — puzzle lost. Grade F · Score ${score(lost_model).to_str()} · Total ${settled.total.to_str()}. Type retry to ease a level, reset to retry at level ${model.level.to_str()}, or new." })
        } else {
            warn = if moves_left(placed) <= 5 { " Only ${moves_left(placed).to_str()} moves left!" } else { "" }
            if digit == 0 {
                accept({ ..placed, message: "Cleared ${cell_name(cell)}.${warn}" })
            } else if clashes(values, cell) {
                accept({ ..placed, message: "${cell_name(cell)} is ${digit.to_str()}, which repeats in its row or column.${warn}" })
            } else {
                accept({ ..placed, message: "${cell_name(cell)} is ${digit.to_str()}.${warn}" })
            }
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
    Retry => "retry"
    Help => ""
    TapOutside => ""
    Ignore => ""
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
        } else if text == "retry" {
            Retry
        } else if text == "help" {
            Help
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

## A primary click on a grid cell of the text view selects it. Presses and
## other non-click pointer traffic are ignored silently; a real click off
## the board is refused loudly, and malformed JSON is junk.
event : Str -> Command
event = |raw| match RocJson.decode(raw) {
    Ok(doc) => {
        tap = Pointer.read(doc)
        valid = tap.release and tap.button == "primary" and tap.is_click
        x = tap.x
        y = tap.y
        if !valid {
            Ignore
        } else if x >= 6 and x <= 20 and y >= 4 and y <= 8 {
            Select((y - 4) * 5 + (x - 6) / 3)
        } else {
            TapOutside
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

goal_line : Model -> Str
goal_line = |model|
    if model.won {
        "GOAL: solved at level ${model.level.to_str()}. Type next to level up (fewer moves and hints, bigger bonus), new for the same level, reset to replay."
    } else if model.lost {
        "GOAL: puzzle lost at level ${model.level.to_str()}. Type retry to ease to level ${ease(model.level).to_str()}, reset to retry at level ${model.level.to_str()}, or new for a fresh puzzle."
    } else {
        "GOAL: fill every row and column with 1-5 once and match all 20 edge clues within ${moves_allowed(model.level).to_str()} moves (level ${model.level.to_str()}) — grade S with no hints, A with 1-2, B with 3-5, C with 6+."
    }

danger_line : Model -> Str
danger_line = |model|
    if model.won {
        "DANGER: none — the grid is locked; moves, notes, hints and undo are refused."
    } else if model.lost {
        "DANGER: out of moves — the grid is locked at grade F and the -200 loss is settled; retry eases a level, reset keeps level ${model.level.to_str()}."
    } else {
        "DANGER: ${moves_left(model).to_str()} moves left and ${hints_left(model).to_str()} hints left; running out of moves loses (grade F, -200). Conflicts ${conflicts(model.values).to_str()} · Clues off ${clues_off(model).to_str()}."
    }

status_line : Model -> Str
status_line = |model| "Score ${score(model).to_str()} · Total ${model.total.to_str()} · Grade ${outcome_grade(model)} · Filled ${filled(model.values).to_str()}/25 · Moves ${model.moves.to_str()}/${moves_allowed(model.level).to_str()} · Hints ${model.hints.to_str()}/${hints_allowed(model.level).to_str()} · Streak ${model.streak.to_str()} · Wins ${model.wins.to_str()} · Losses ${model.losses.to_str()}"

## The next cell a button player would work on, from public information
## only: the first empty cell, else the first clashing cell, else the first
## open cell — never the selected cell itself.
target_cell : Model -> U64
target_cell = |model| {
    empty = List.fold(all_cells, no_cell, |at, c| if at == no_cell and c != model.selected and (List.get(model.values, c) ?? 0) == 0 { c } else { at })
    clashing = List.fold(all_cells, no_cell, |at, c| if at == no_cell and c != model.selected and clashes(model.values, c) { c } else { at })
    open = List.fold(all_cells, no_cell, |at, c| if at == no_cell and c != model.selected and !is_given(model, c) { c } else { at })
    if empty != no_cell { empty } else if clashing != no_cell { clashing } else { open }
}

## State-aware buttons, each one a command exactly as typed in the text box
## or terminal, and each one live in the state that shows it: heights for
## the selected cell (never its current height, never a given), a select
## for the next cell to work on, hint only while hints remain, undo only
## with something to undo, reset only once something is spent, and the
## end-of-puzzle verbs only once the puzzle is over.
buttons : Model -> List(Str)
buttons = |model|
    if model.won {
        ["next", "new", "reset"]
    } else if model.lost {
        ["retry", "reset", "new"]
    } else {
        current = List.get(model.values, model.selected) ?? 0
        height_buttons = if model.selected == no_cell or is_given(model, model.selected) { [] } else { List.map(List.keep_if(List.append(heights, 0), |d| d != current), |d| d.to_str()) }
        target = target_cell(model)
        select_button = if target == no_cell { [] } else { ["select ${lower_ascii(cell_name(target))}"] }
        hint_button = if model.hints < hints_allowed(model.level) { ["hint"] } else { [] }
        undo_button = if List.is_empty(model.undo) { [] } else { ["undo"] }
        reset_button = if pristine(model) { [] } else { ["reset"] }
        List.join([height_buttons, select_button, hint_button, undo_button, ["new"], reset_button])
    }

buttons_line : Model -> Str
buttons_line = |model| "Buttons: ${Str.join_with(buttons(model), " | ")}"

view : Model -> Str
view = |model| {
    state = if model.won { "solved" } else if model.lost { "lost" } else { "playing" }
    title = "SKYSCRAPERS 5x5 · level ${model.level.to_str()} · ${state}"
    "${title}\n${Str.join_with(grid_lines(model), "\n")}\n${goal_line(model)}\n${danger_line(model)}\n${status_line(model)}\n${model.message}\n${buttons_line(model)}\n${help_line}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

note_text : U8 -> Str
note_text = |marks| if marks == 0 { "" } else { mask_digits(marks) }

clue_text : List(U64) -> Str
clue_text = |line| Str.join_with(List.map(line, |n| n.to_str()), "")

## The pre-campaign digest of the puzzle and the player's grid, kept only so
## legacy snapshots still restore. It covered neither hints nor moves, so a
## hint-then-undo history hashed exactly like an empty one.
legacy_hash : Model -> U64
legacy_hash = |model| {
    won_flag = if model.won { 1 } else { 0 }
    words = List.concat(List.concat(model.values, model.notes), [model.selected.to_u8_wrap(), won_flag])
    List.fold(words, Rng.step(U64.bitwise_xor(model.puzzle, 7046029254386353131)), |h, w| Rng.step(U64.bitwise_xor(h, w.to_u64())))
}

## A deterministic digest of the puzzle, the grid and the whole campaign
## state (hints, moves, level, streak, wins, losses, lost, credited, total),
## so editing a snapshot's history to refund a hint or a loss no longer
## replays to the stored hash.
hash : Model -> U64
hash = |model| {
    words = [model.hints, model.moves, model.level, model.streak, model.wins, model.losses, if model.lost { 1 } else { 0 }, if model.credited { 1 } else { 0 }]
    with_words = List.fold(words, legacy_hash(model), |h, w| Rng.step(U64.bitwise_xor(h, w)))
    List.fold(Str.to_utf8(model.total.to_str()), with_words, |h, b| Rng.step(U64.bitwise_xor(h, b.to_u64())))
}

## Public records hold the clues, the givens, the player's grid and the
## campaign state, never the solution and never the seed or puzzle number,
## either of which would regenerate the deal.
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
    outcome = if model.won { "won" } else if model.lost { "lost" } else { "in_progress" }
    given_cells = List.keep_if(all_cells, |c| is_given(model, c))
    RocJson.encode_or(RocJson.Object([
        { key: "app_id", value: RocJson.String("skyscrapers-puzzle") },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "total", value: RocJson.Number(model.total.to_str()) },
        { key: "streak", value: RocJson.Number(model.streak.to_str()) },
        { key: "wins", value: RocJson.Number(model.wins.to_str()) },
        { key: "losses", value: RocJson.Number(model.losses.to_str()) },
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
        { key: "moves_left", value: RocJson.Number(moves_left(model).to_str()) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "hints_left", value: RocJson.Number(hints_left(model).to_str()) },
        { key: "grade", value: if model.won or model.lost { RocJson.String(outcome_grade(model)) } else { RocJson.Null } },
        { key: "projected_grade", value: RocJson.String(grade(model.hints)) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "lost", value: RocJson.Bool(model.lost) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "board", value: RocJson.String(Str.join_with(grid_lines(model), "\n")) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "history_length", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("skyscrapers-puzzle") },
            { key: "result_kind", value: RocJson.String("puzzle") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome) },
            { key: "summary", value: RocJson.String("level ${model.level.to_str()}: ${filled(model.values).to_str()} of 25 cells, ${model.moves.to_str()} moves, grade ${outcome_grade(model)}") },
        ]) },
    ]), "{}")
}

## Canonical complete state: the seed and every accepted command, plus the
## hash, which must agree with a replay of the commands. The campaign is
## additive: it is rebuilt by replaying the same history, and a legacy
## snapshot whose hash was taken before the campaign fields existed still
## restores through the legacy digest. New snapshots are written with the
## full hash, so a tampered history is refused.
snapshot_body : Model -> Str
snapshot_body = |model| HistorySave.write(model.seed, model.history, hash(model))

restore_body : Str -> Model
restore_body = |text| {
    current = HistorySave.restore(text, init, |m, line| update(m, 0, line), |m| m.history, hash)
    if current != init(0) {
        current
    } else {
        HistorySave.restore(text, init, |m, line| update(m, 0, line), |m| m.history, legacy_hash)
    }
}

## The message line rides along in the snapshot, so a world host that restores
## the snapshot publishes the same records (#32066). Older snapshots without
## it restore as before, and a refused one still restores the fresh game.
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
id_raw_snapshot = |model| HistorySave.with_note(snapshot_body(model), "message", model.message)

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| HistorySave.keep_note(text, "message", restore_body(text), |m| m.message, |m, note| { ..m, message: note }, snapshot)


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

## A refused command is loud (ERROR or NOTICE) and changes nothing else:
## same hash, history, grid, moves, hints and total.
loud_refusal : Model, Str -> Bool
loud_refusal = |model, command| {
    next = update(model, 0, command)
    loud = Str.starts_with(next.message, "ERROR:") or Str.starts_with(next.message, "NOTICE:")
    loud and hash(next) == hash(model) and next.history == model.history and next.values == model.values and next.moves == model.moves and next.hints == model.hints and next.total == model.total
}

## Presses a command only if the current Buttons row offers it verbatim.
press : Model, Str -> Model
press = |model, command| if List.contains(buttons(model), command) { update(model, 0, command) } else { { ..model, message: "TEST-FAIL not a button: ${command}" } }

first_empty : Model -> U64
first_empty = |model| List.fold(all_cells, no_cell, |at, c| if at == no_cell and (List.get(model.values, c) ?? 0) == 0 { c } else { at })

first_open : Model -> U64
first_open = |model| List.fold(all_cells, no_cell, |at, c| if at == no_cell and !is_given(model, c) { c } else { at })

## Wins using only Buttons-row commands: select the first empty cell, then
## press its height, until the puzzle is solved.
button_win : Model, U64 -> Model
button_win = |model, steps|
    if model.won or model.lost or steps >= 100 {
        model
    } else if model.selected == no_cell or (List.get(model.values, model.selected) ?? 0) != 0 {
        button_win(press(model, "select ${lower_ascii(cell_name(first_empty(model)))}"), steps + 1)
    } else {
        button_win(press(model, (List.get(model.solution, model.selected) ?? 0).to_str()), steps + 1)
    }

## Loses using only Buttons-row commands: toggle the first open cell between
## heights 1 and 2 until the move budget runs out.
button_lose : Model, U64 -> Model
button_lose = |model, steps|
    if model.won or model.lost or steps >= 200 {
        model
    } else if model.selected != first_open(model) {
        button_lose(press(model, "select ${lower_ascii(cell_name(first_open(model)))}"), steps + 1)
    } else if (List.get(model.values, model.selected) ?? 0) == 1 {
        button_lose(press(model, "2"), steps + 1)
    } else {
        button_lose(press(model, "1"), steps + 1)
    }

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

expect hash(init(0)) == 9158472726360826330 and legacy_hash(init(0)) == 18064998346206809107

expect {
    m = play(0, solve_commands(init(0)))
    m.won and m.moves == 25 and m.hints == 0 and score(m) == 1125 and m.total == 1125 and m.wins == 1 and m.streak == 1 and m.level == 1 and m.message == "Solved in 25 moves. Grade S · Score 1125 · Total 1125. Type next to level up." and hash(m) == 5865505100062576022 and buttons(m) == ["next", "new", "reset"] and loud_refusal(m, "a1 3") and loud_refusal(m, "undo") and loud_refusal(m, "hint") and loud_refusal(m, "select a1")
}

expect {
    m = play(0, ["a1 5", "a2 5"])
    m.message == "A2 is 5, which repeats in its row or column." and conflicts(m.values) == 2 and score(m) == -50 and hash(m) == 11970539947792041353 and !m.won
}

expect {
    m = play(0, ["b3 5", "select a1", "4", "note c2 125", "note c2 1", "undo", "clear b3", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":10,\"y\":5}"])
    m.history == ["B3 5", "select A1", "A1 4", "note C2 125", "note C2 1", "undo", "B3 0", "select B2"] and m.message == "Selected B2." and hash(m) == 7663251627422068429
}

expect {
    m = play(0, ["note c2 125"])
    (List.get(m.notes, 11) ?? 0) == 38 and m.message == "Pencil marks in C2: 125." and loud_refusal(update(m, 0, "c2 4"), "note c2 3")
}

# A full first row of 1 to 5 shows five towers from the left and one from the
# right, against clues of 1 and 3.
expect {
    m = play(0, ["a1 1", "a2 2", "a3 3", "a4 4", "a5 5"])
    clues_off(m) == 2 and score(m) == 75 and status_line(m) == "Score 75 · Total 0 · Grade S · Filled 5/25 · Moves 5/60 · Hints 0/10 · Streak 0 · Wins 0 · Losses 0" and hash(m) == 17662621406342569788
}

# New while playing is a forfeit: -100, a loss, the streak gone, level eased
# (already at the floor here), and the deal still advances deterministically.
expect {
    m = play(0, ["new"])
    m.puzzle == 8748534153485358512 and digits(m.solution) == "3512412435243515124343512" and clue_text(m.clues.left) == "24312" and hash(m) == 12294930453589194464 and m.history == ["new"] and m.losses == 1 and m.total == -100 and m.level == 1 and Str.starts_with(m.message, "Forfeited (-100") and loud_refusal(m, "reset")
}

expect grid_lines(play(0, ["select b2", "note c3 24"])) == ["       1  2  3  4  5", "       1  2  5  4  3", "     +---------------+", "A  1 | .  .  .  .  . | 3", "B  2 | . [.] .  .  . | 2", "C  4 | .  .  *  .  . | 1", "D  3 | .  .  .  .  . | 2", "E  2 | .  .  .  .  . | 2", "     +---------------+", "       2  2  1  2  2"]

expect {
    m = init(6)
    hash(m) == 9812184571559011695 and (List.get(grid_lines(m), 3) ?? "") == "A  2 | . (2) .  .  . | 1" and List.all(["a2 3", "clear a2", "note a2 1", "a2 1"], |bad| loud_refusal(m, bad))
}

# Snapshots replay to the same state and refuse tampering; a legacy snapshot
# (hash taken before the campaign fields existed) still restores, and a
# history edited to refund a hint no longer replays to the stored hash.
expect {
    m = play(3, ["a1 2", "note b2 35", "select c3", "5", "undo", "new", "d4 5"])
    forged = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("3") },
        { key: "history", value: RocJson.from_strings(m.history) },
        { key: "hash", value: RocJson.String("1") },
    ]), "{}")
    legacy = play(3, ["a1 2", "note b2 35"])
    legacy_text = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("3") },
        { key: "history", value: RocJson.from_strings(legacy.history) },
        { key: "hash", value: RocJson.String(legacy_hash(legacy).to_str()) },
    ]), "{}")
    hinted = play(0, ["hint", "undo"])
    refund = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("0") },
        { key: "history", value: RocJson.from_strings([]) },
        { key: "hash", value: RocJson.String(hash(hinted).to_str()) },
    ]), "{}")
    restore(snapshot(m)) == m and restore(forged) == init(0) and restore("{}") == init(0) and restore(legacy_text) == legacy and restore(snapshot(hinted)) == hinted and restore(refund) == init(0)
}

# Junk and refused commands are loud and change nothing but the message;
# non-click pointer traffic is ignored exactly.
expect {
    m = init(4)
    List.all(["", "f1 2", "a6 2", "a1 6", "a1 0", "5", "clear a1", "note a1 6", "note a1 0", "note a1", "select z9", "undo", "reset", "next", "retry", "help", "fly", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":5,\"y\":4}", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":21,\"y\":4}"], |bad| loud_refusal(m, bad)) and Str.starts_with(update(m, 0, "fly").message, "ERROR:") and Str.starts_with(update(m, 0, "next").message, "NOTICE:") and update(m, 0, "{\"type\":\"pointer\",\"event\":\"press\",\"button\":\"primary\",\"is_click\":false,\"x\":7,\"y\":4}") == m
}

# A hint fills the first empty-or-wrong non-given cell with its solution
# height and costs 150: seed 0 opens 5, so one hint scores 25 - 150.
expect {
    m = play(0, ["hint"])
    digits(m.values) == "5000000000000000000000000" and m.hints == 1 and m.moves == 1 and score(m) == -125 and m.message == "Hint: A1 is 5 (-150, 9 hints left)." and m.history == ["hint"]
}
expect {
    m = play(0, ["a1 1", "hint"])
    digits(m.values) == "5000000000000000000000000" and m.hints == 1 and score(m) == -125 and m.message == "Hint: A1 is 5 (-150, 9 hints left)."
}
# Seed 6 gives A2, so the hint goes to A1 instead.
expect {
    m = play(6, ["hint"])
    digits(m.values) == "4200000000000000000000000" and m.message == "Hint: A1 is 4 (-150, 9 hints left)."
}
# Undoing a hint restores the cell but refunds neither the hint nor the move.
expect {
    m = play(0, ["hint", "undo"])
    digits(m.values) == "0000000000000000000000000" and m.hints == 1 and m.moves == 1 and score(m) == -150 and Str.contains(m.message, "not refunded")
}

# Hints are capped per level, so hint-spam cannot solve a puzzle any more:
# ten hints land at level 1 and the rest refuse loudly.
expect {
    m = play(0, List.repeat("hint", 25))
    !m.won and !m.lost and m.hints == 10 and m.moves == 10 and score(m) == -1250 and Str.starts_with(m.message, "NOTICE: no hints left") and !List.contains(buttons(m), "hint") and grade(m.hints) == "C"
}
expect grade(0) == "S" and grade(1) == "A" and grade(2) == "A" and grade(3) == "B" and grade(5) == "B" and grade(6) == "C"
expect moves_allowed(1) == 60 and moves_allowed(2) == 55 and moves_allowed(7) == 30 and moves_allowed(20) == 30 and hints_allowed(1) == 10 and hints_allowed(2) == 9 and hints_allowed(8) == 3 and hints_allowed(20) == 3 and win_bonus(1) == 500 and win_bonus(3) == 700

# Next is refused before a win; after one it escalates (level 2: 55 moves,
# 9 hints, 600 bonus) while new after a win stays at the same level free.
expect loud_refusal(init(0), "next")
expect {
    won = play(0, solve_commands(init(0)))
    m = update(won, 0, "next")
    same_level = update(won, 0, "new")
    !m.won and m.level == 2 and m.puzzle == 8748534153485358512 and m.hints == 0 and m.moves == 0 and m.total == 1125 and m.streak == 1 and m.wins == 1 and m.message == "Next puzzle at level 2: 55 moves, 9 hints, win bonus 600." and List.last(m.history) == Ok("next") and m.puzzle == play(0, ["new"]).puzzle and same_level.level == 1 and same_level.total == 1125 and same_level.losses == 0
}

# Snapshots replay hints exactly, and the score and hint count are recorded
# without the solution, the seed or the puzzle number.
expect {
    m = play(0, ["hint", "a2 4", "hint"])
    restore(snapshot(m)) == m and m.history == ["hint", "A2 4", "hint"] and score(m) == -225
}
expect {
    m = play(0, ["hint"])
    Str.contains(records(m), "\"score\":-125") and Str.contains(records(m), "\"hints\":1") and Str.contains(records(m), "\"level\":1") and Str.contains(records(m), "\"total\":0") and !Str.contains(records(m), "\"seed\"") and !Str.contains(records(m), "\"puzzle\":") and !Str.contains(view(m), "seed=") and !Str.contains(view(m), "[Hint]")
}

# The view carries GOAL, DANGER, score/grade and a verbatim state-aware
# Buttons row: no dead or capitalised buttons, heights only for a selected
# open cell, undo/reset only once something is spent.
expect {
    fresh = init(0)
    selected = play(0, ["select b2"])
    placed = play(0, ["select a1", "5"])
    Str.contains(view(fresh), "SKYSCRAPERS 5x5 · level 1 · playing") and Str.contains(view(fresh), "GOAL: fill every row and column with 1-5 once") and Str.contains(view(fresh), "DANGER: 60 moves left and 10 hints left") and Str.contains(view(fresh), "Score 0 · Total 0 · Grade S") and buttons(fresh) == ["select a1", "hint", "new"] and buttons(selected) == ["1", "2", "3", "4", "5", "select a1", "hint", "new", "reset"] and buttons(placed) == ["1", "2", "3", "4", "0", "select a2", "hint", "undo", "new", "reset"] and Str.contains(view(placed), "Buttons: 1 | 2 | 3 | 4 | 0 | select a2 | hint | undo | new | reset") and List.all(List.join([buttons(fresh), buttons(selected), buttons(placed)]), |b| b == lower_ascii(b))
}

# Button-only play to completion: win at level 1, next escalates to level 2,
# toggling one cell burns the 55-move budget and loses at grade F, retry
# eases back to level 1 on the same puzzle, and the retry wins. Reset after
# the loss would have kept level 2.
expect {
    won1 = button_win(init(0), 0)
    lvl2 = press(won1, "next")
    lost2 = button_lose(lvl2, 0)
    reset_lost = press(lost2, "reset")
    retry = press(lost2, "retry")
    won2 = button_win(retry, 0)
    won1.won and grade(won1.hints) == "S" and won1.total == 1125 and lvl2.level == 2 and lost2.lost and outcome_grade(lost2) == "F" and lost2.moves == 55 and lost2.total == 925 and lost2.losses == 1 and lost2.streak == 0 and Str.contains(lost2.message, "Grade F") and buttons(lost2) == ["retry", "reset", "new"] and loud_refusal(lost2, "next") and loud_refusal(lost2, "hint") and reset_lost.level == 2 and !reset_lost.lost and retry.level == 1 and !retry.lost and retry.moves == 0 and retry.puzzle == lvl2.puzzle and retry.total == 925 and filled(retry.values) == List.count_if(all_cells, |c| is_given(retry, c)) and won2.won and won2.total == 2050 and won2.wins == 2 and won2.losses == 1 and won2.streak == 1
}

# Button-only win on a deal with a given (seed 6 gives A2): 24 placements.
expect {
    m = button_win(init(6), 0)
    m.won and m.moves == 24 and score(m) == 1100 and m.total == 1100
}

# Reset preserves the setup and the hints spent, so hint-then-reset cannot
# farm a clean grade; replaying a won puzzle earns nothing twice.
expect {
    m = play(0, ["hint", "reset"])
    solved_after = List.fold(solve_commands(m), m, |acc, command| update(acc, 0, command))
    won = play(0, solve_commands(init(0)))
    replayed = List.fold(solve_commands(won), update(won, 0, "reset"), |acc, command| update(acc, 0, command))
    digits(m.values) == "0000000000000000000000000" and m.hints == 1 and score(m) == -150 and m.puzzle == 0 and m.level == 1 and m.history == ["hint", "reset"] and Str.contains(m.message, "hints spent stay spent") and solved_after.won and grade(solved_after.hints) == "A" and score(solved_after) == 975 and solved_after.total == 975 and replayed.won and replayed.total == 1125 and replayed.wins == 1 and replayed.streak == 1
}

# Undo/redo cycles burn moves, and new after a loss settles nothing twice.
expect {
    cycled = play(0, ["a1 1", "undo", "a1 1", "undo"])
    lost = button_lose(init(0), 0)
    fresh = update(lost, 0, "new")
    cycled.moves == 2 and digits(cycled.values) == "0000000000000000000000000" and score(cycled) == 0 and lost.lost and lost.moves == 60 and lost.total == -200 and fresh.level == 1 and fresh.total == -200 and fresh.losses == 1 and Str.contains(fresh.message, "eased after the loss")
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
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
