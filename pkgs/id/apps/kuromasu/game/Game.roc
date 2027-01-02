import lib.RocJson
import lib.Pointer
import rng.Rng
import lib.RocList
import primitives.Cohort

# Kuromasu: a seeded 7x7 grid. The seed scatters shaded cells that never touch
# and keep the white cells connected, then numbers a few white cells with how
# many white cells they see along their row and column, themselves included.
# A bounded search adds numbers until the shading is the only answer, or adds
# one more whenever the search runs out of budget. The player shades cells and
# wins when every number sees its count, no two shaded cells touch and the
# white cells are one piece.

Undo : { cell : U64, mark : U8 }

Command : [
    Reset,
    NewPuzzle,
    NextPuzzle,
    Hint,
    Mark(U64, U8),
    Cycle(U64),
    UndoLast,
    Invalid,
]

Model : {
    difficulty : Str,
    seed : U64,
    puzzle : U64,
    clues : List(U64),
    shade : List(Bool),
    marks : List(U8),
    undo : List(Undo),
    moves : U64,
    hints : U64,
    won : Bool,
    message : Str,
    history : List(Str),
}

Search : { state : List(U8), found : List(List(Bool)), visits : U64, over : Bool }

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

side : U64
side = 7

cell_count : U64
cell_count = 49

no_cell : U64
no_cell = 49

## The most cells one uniqueness search may visit before it gives up.
budget : U64
budget = 1000

help_line : Str
help_line = "shade B3, keep B3 or clear B3 marks a cell, B3 alone cycles it, hint (-150), undo, next, new, reset"

goal_line : Str
goal_line = "Goal: every number sees exactly its count of white cells, shaded cells never touch, and the white cells stay connected."

buttons_line : Str
buttons_line = "[Hint] [Undo] [Next] [Reset]"

## Points one hint costs, charged whether or not the hint is later undone.
hint_cost : I64
hint_cost = 150

intro : Str
intro = "Shade cells so each number sees exactly that many white cells along its row and column, itself included, no two shaded cells touch, and the white cells stay connected."

all_cells : List(U64)
all_cells = count_to(cell_count)

lines : List(U64)
lines = count_to(side)

count_to : U64 -> List(U64)
count_to = |n| List.map_with_index(List.repeat(0, n), |_zero, i| i)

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
        clues: made.clues,
        shade: made.shade,
        marks: List.repeat(0, cell_count),
        undo: [],
        moves: 0,
        hints: 0,
        won: Bool.False,
        message: intro,
        history: [],
    }
}

## The orthogonal neighbours of a cell: right, down, left, up.
neighbours : U64 -> List(U64)
neighbours = |c| {
    x = c % side
    y = c / side
    right = if x + 1 < side { [c + 1] } else { [] }
    down = if y + 1 < side { [c + side] } else { [] }
    left = if x > 0 { [c - 1] } else { [] }
    up = if y > 0 { [c - side] } else { [] }
    List.concat(List.concat(right, down), List.concat(left, up))
}

cell_bits : List(U64)
cell_bits = List.map(all_cells, |c| U64.shl_wrap(1, c.to_u8_wrap()))

cell_bit : U64 -> U64
cell_bit = |c| List.get(cell_bits, c) ?? 0

## Which cells are reachable from start through cells that pass ok, as a
## 49-bit U64 mask plus the count of reached cells.
reach_mask : U64, (U64 -> Bool) -> { mask : U64, count : U64 }
reach_mask = |start, ok| flood_mask([start], cell_bit(start), 1, ok)

try_step : U64, { mask : U64, count : U64, next : List(U64) }, (U64 -> Bool) -> { mask : U64, count : U64, next : List(U64) }
try_step = |n, acc, ok| {
    b = cell_bit(n)
    if U64.bitwise_and(acc.mask, b) == 0 and ok(n) {
        { mask: U64.bitwise_or(acc.mask, b), count: acc.count + 1, next: List.append(acc.next, n) }
    } else {
        acc
    }
}

flood_mask : List(U64), U64, U64, (U64 -> Bool) -> { mask : U64, count : U64 }
flood_mask = |frontier, seen, count, ok| {
    if list_empty(frontier) {
        { mask: seen, count }
    } else {
        out = List.fold(frontier, { mask: seen, count, next: [] }, |acc, c| {
            x = c % side
            y = c / side
            a1 = if x + 1 < side { try_step(c + 1, acc, ok) } else { acc }
            a2 = if y + 1 < side { try_step(c + side, a1, ok) } else { a1 }
            a3 = if x > 0 { try_step(c - 1, a2, ok) } else { a2 }
            if y > 0 { try_step(c - side, a3, ok) } else { a3 }
        })
        flood_mask(out.next, out.mask, out.count, ok)
    }
}

## How many separate pieces the cells passing ok form.
parts : (U64 -> Bool) -> U64
parts = |ok| {
    out = List.fold(all_cells, { seen: 0, count: 0 }, |acc, c| {
        b = cell_bit(c)
        if U64.bitwise_and(acc.seen, b) == 0 and ok(c) {
            piece = reach_mask(c, ok)
            { seen: U64.bitwise_or(acc.seen, piece.mask), count: acc.count + 1 }
        } else {
            acc
        }
    })
    out.count
}

## A Fisher-Yates shuffle of 0 to n - 1.
shuffle : U64, U64 -> { items : List(U64), r : U64 }
shuffle = |r, n| shuffle_from(count_to(n), n - 1, r)

shuffle_from : List(U64), U64, U64 -> { items : List(U64), r : U64 }
shuffle_from = |items, i, r| {
    if i == 0 {
        { items: items, r: r }
    } else {
        r1 = Rng.step(r)
        j = r1 % (i + 1)
        a = List.get(items, i) ?? 0
        b = List.get(items, j) ?? 0
        swapped = RocList.replace_at(RocList.replace_at(items, i, b), j, a)
        shuffle_from(swapped, i - 1, r1)
    }
}

at = |items, index| List.get(items, index) ?? 0

walk_right : U64, U64, (U64 -> Bool), U64 -> U64
walk_right = |k, rem, pass, n| if rem == 0 or !pass(k) { n } else if rem == 1 { n + 1 } else { walk_right(k + 1, rem - 1, pass, n + 1) }

walk_left : U64, U64, (U64 -> Bool), U64 -> U64
walk_left = |k, rem, pass, n| if rem == 0 or !pass(k) { n } else if rem == 1 { n + 1 } else { walk_left(k - 1, rem - 1, pass, n + 1) }

walk_down : U64, U64, (U64 -> Bool), U64 -> U64
walk_down = |k, rem, pass, n| if rem == 0 or !pass(k) { n } else if rem == 1 { n + 1 } else { walk_down(k + side, rem - 1, pass, n + 1) }

walk_up : U64, U64, (U64 -> Bool), U64 -> U64
walk_up = |k, rem, pass, n| if rem == 0 or !pass(k) { n } else if rem == 1 { n + 1 } else { walk_up(k - side, rem - 1, pass, n + 1) }

## Cells seen from c along its row and column, c itself included, walking
## outward while pass holds.
sight : U64, (U64 -> Bool) -> U64
sight = |c, pass| {
    x = c % side
    y = c / side
    1 +
        walk_right(c + 1, side - 1 - x, pass, 0) +
        walk_down(c + side, side - 1 - y, pass, 0) +
        (if x > 0 { walk_left(c - 1, x, pass, 0) } else { 0 }) +
        (if y > 0 { walk_up(c - side, y, pass, 0) } else { 0 })
}

## What every white cell of a shading sees, and 0 for shaded cells.
counts : List(Bool) -> List(U64)
counts = |shade| List.map(all_cells, |c|
    if List.get(shade, c) ?? Bool.True { 0 } else { sight(c, |k| !(List.get(shade, k) ?? Bool.True)) })

# --- the solver: 0 undecided, 1 shaded, 2 white ----------------------------------

first_open : List(U8), U64 -> U64
first_open = |state, i| if i >= cell_count or (List.get(state, i) ?? 0) != 1 { i } else { first_open(state, i + 1) }

clue_fits : List(U8), U64, List(U64) -> Bool
clue_fits = |state, k, clues| {
    want = at(clues, k)
    if want == 0 {
        Bool.True
    } else {
        high = sight(k, |j| (List.get(state, j) ?? 0) != 1)
        if high < want {
            Bool.False
        } else {
            low = sight(k, |j| (List.get(state, j) ?? 0) == 2)
            low <= want
        }
    }
}

## Whether deciding cell c keeps shaded cells apart, the open cells connected
## and every number in c's row and column within reach of its count.
fits : List(U8), U64, List(U64) -> Bool
fits = |state, c, clues| {
    x = c % side
    y = c / side
    spaced = if (List.get(state, c) ?? 0) == 1 {
        left = x > 0 and (List.get(state, c - 1) ?? 0) == 1
        up = c >= side and (List.get(state, c - side) ?? 0) == 1
        if left or up {
            Bool.False
        } else {
            open = |k| (List.get(state, k) ?? 0) != 1
            total = List.count_if(state, |v| v != 1)
            reach_mask(first_open(state, 0), open).count == total
        }
    } else {
        Bool.True
    }
    spaced and List.all(lines, |i| clue_fits(state, y * side + i, clues) and clue_fits(state, i * side + x, clues))
}

## Up to limit shadings that meet the numbers, searching cells in reading
## order, white before shaded, and giving up past the visit budget.
solve : List(U64), U64 -> { found : List(List(Bool)), over : Bool }
solve = |clues, limit| {
    out = search({ state: List.repeat(0, cell_count), found: [], visits: 0, over: Bool.False }, 0, clues, limit)
    { found: out.found, over: out.over }
}

search : Search, U64, List(U64), U64 -> Search
search = |before, c, clues, limit| {
    s = { ..before, visits: before.visits + 1 }
    if s.visits > budget {
        { ..s, over: Bool.True }
    } else if List.len(s.found) >= limit {
        s
    } else if c == cell_count {
        { ..s, found: List.append(s.found, List.map(s.state, |v| v == 1)) }
    } else {
        options = if at(clues, c) > 0 { [2] } else { [2, 1] }
        done = List.fold(options, s, |acc, v| {
            if List.len(acc.found) >= limit or acc.over {
                acc
            } else {
                trial = RocList.replace_at(acc.state, c, v)
                if fits(trial, c, clues) {
                    search({ ..acc, state: trial }, c + 1, clues, limit)
                } else {
                    acc
                }
            }
        })
        { ..done, state: RocList.replace_at(done.state, c, 0) }
    }
}

## The first cell from i on whose white cell in order holds no number yet.
next_unclued : List(U64), List(U64), List(U64), U64 -> U64
next_unclued = |clues, whites, order, i| {
    c = at(whites, at(order, i))
    if i >= List.len(order) or at(clues, c) == 0 { i } else { next_unclued(clues, whites, order, i + 1) }
}

## The cell whose number rules out the other shading: a cell white in the
## answer but shaded there, or else a white cell that sees a different count.
splitter : List(Bool), List(Bool), List(U64), List(U64) -> U64
splitter = |shade, other, seen, clues| {
    white = |c| !(List.get(shade, c) ?? Bool.True)
    other_shaded = |c| List.get(other, c) ?? Bool.False
    shaded_there = List.keep_if(all_cells, |c| white(c) and other_shaded(c))
    match List.first(shaded_there) {
        Ok(c) => c
        Err(_) => {
            other_seen = counts(other)
            differ = List.keep_if(all_cells, |c| white(c) and !other_shaded(c) and at(clues, c) == 0 and at(other_seen, c) != at(seen, c))
            List.first(differ) ?? no_cell
        }
    }
}

generate : U64 -> { clues : List(U64), shade : List(Bool) }
generate = |puzzle| {
    r1 = Rng.step(U64.bitwise_xor(puzzle, 11400714819323198485))
    target = 9 + r1 % 5
    start = { shade: List.repeat(Bool.False, cell_count), count: 0, r: r1 }
    shaded = List.fold(List.repeat(0, 80), start, |acc, _k| {
        r2 = Rng.step(acc.r)
        c = r2 % cell_count
        taken = List.get(acc.shade, c) ?? Bool.True
        crowded = List.any(neighbours(c), |n| List.get(acc.shade, n) ?? Bool.False)
        if acc.count >= target or taken or crowded {
            { ..acc, r: r2 }
        } else {
            trial = RocList.replace_at(acc.shade, c, Bool.True)
            if parts(|k| !(List.get(trial, k) ?? Bool.True)) == 1 {
                { shade: trial, count: acc.count + 1, r: r2 }
            } else {
                { ..acc, r: r2 }
            }
        }
    })
    shade = shaded.shade
    seen = counts(shade)
    whites = List.keep_if(all_cells, |c| !(List.get(shade, c) ?? Bool.True))
    order = shuffle(shaded.r, List.len(whites)).items
    first_clues = List.fold(List.take_first(order, 6), List.repeat(0, cell_count), |clues, i| {
        c = at(whites, i)
        RocList.replace_at(clues, c, at(seen, c))
    })
    settled = List.fold(all_cells, { clues: first_clues, next: 6, done: Bool.False }, |acc, _round| {
        if acc.done {
            acc
        } else {
            result = solve(acc.clues, 2)
            if result.over {
                i = next_unclued(acc.clues, whites, order, acc.next)
                c = at(whites, at(order, i))
                { ..acc, clues: RocList.replace_at(acc.clues, c, at(seen, c)), next: i }
            } else {
                match List.first(List.keep_if(result.found, |s| s != shade)) {
                    Ok(other) => {
                        pick = splitter(shade, other, seen, acc.clues)
                        { ..acc, clues: RocList.replace_at(acc.clues, pick, at(seen, pick)) }
                    }
                    Err(_) => { ..acc, done: Bool.True }
                }
            }
        }
    })
    { clues: settled.clues, shade: shade }
}

# --- the player's grid -------------------------------------------------------------

mark_at : Model, U64 -> U8
mark_at = |model, c| List.get(model.marks, c) ?? 0

clue_at : Model, U64 -> U64
clue_at = |model, c| at(model.clues, c)

is_white : Model, U64 -> Bool
is_white = |model, c| mark_at(model, c) != 1

shaded_count : Model -> U64
shaded_count = |model| List.count_if(model.marks, |m| m == 1)

seen_from : Model, U64 -> U64
seen_from = |model, c| sight(c, |k| is_white(model, k))

## Numbers that do not yet see exactly their count.
clues_off : Model -> U64
clues_off = |model| List.count_if(all_cells, |c| clue_at(model, c) > 0 and seen_from(model, c) != clue_at(model, c))

## A number that already sees fewer cells than its count, which shading more
## can never fix.
short : Model, U64 -> Bool
short = |model, c| clue_at(model, c) > 0 and seen_from(model, c) < clue_at(model, c)

clues_total : Model -> U64
clues_total = |model| List.count_if(all_cells, |c| clue_at(model, c) > 0)

## Numbers that already see fewer cells than their count.
short_count : Model -> U64
short_count = |model| List.count_if(all_cells, |c| short(model, c))

## Live score from the visible board only, never the hidden shading, so it
## cannot leak the answer: 100 per satisfied number, penalties for touching
## shaded cells, split whites, numbers that see too few, moves and hints,
## and a bonus for solving.
score : Model -> I64
score = |model| {
    satisfied = (clues_total(model) - clues_off(model)).to_i64_wrap()
    extra_parts = if white_parts(model) > 1 { white_parts(model) - 1 } else { 0 }
    bonus = if model.won { 1000 } else { 0 }
    satisfied * 100 - touching(model).to_i64_wrap() * 75 - extra_parts.to_i64_wrap() * 75 - short_count(model).to_i64_wrap() * 50 - model.hints.to_i64_wrap() * hint_cost - model.moves.to_i64_wrap() * 2 + bonus
}

## The conflicts on the board right now, in words, or "" when there are none.
warning_text : Model -> Str
warning_text = |model| {
    touching_part = if touching(model) > 0 { ["shaded cells touch"] } else { [] }
    short_part = if short_count(model) > 0 { ["a number sees too few white cells"] } else { [] }
    split_part = if white_parts(model) > 1 { ["white cells are split into ${white_parts(model).to_str()} parts"] } else { [] }
    Str.join_with(List.concat(List.concat(touching_part, short_part), split_part), "; ")
}

## A shaded cell beside another shaded cell.
touches : Model, U64 -> Bool
touches = |model, c| mark_at(model, c) == 1 and List.any(neighbours(c), |n| mark_at(model, n) == 1)

touching : Model -> U64
touching = |model| List.fold(all_cells, 0, |count, c| {
    here = mark_at(model, c) == 1
    across = if here and c % side + 1 < side and mark_at(model, c + 1) == 1 { 1 } else { 0 }
    below = if here and c + side < cell_count and mark_at(model, c + side) == 1 { 1 } else { 0 }
    count + across + below
})

white_parts : Model -> U64
white_parts = |model| parts(|k| is_white(model, k))

solved : Model -> Bool
solved = |model| clues_off(model) == 0 and touching(model) == 0 and white_parts(model) == 1

# --- commands --------------------------------------------------------------------

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(id_diff_parts) =>
            if id_diff_parts.before == "difficulty" or id_diff_parts.before == "DIFFICULTY" or id_diff_parts.before == "Difficulty" {
                match Cohort.parse_difficulty(id_diff_parts.after) {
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
        note = feedback(model, command)
        if note == "" or note == model.message {
            model
        } else {
            { ..model, message: note }
        }
    } else {
        { ..next, history: List.append(model.history, canonical(next, command)) }
    }
}

## Why a command changed nothing, so mistakes are never silent. Feedback is
## message-only: it is never recorded in the history a snapshot replays.
feedback : Model, Command -> Str
feedback = |model, command| match command {
    Invalid => "Not a command. Try shade B3, keep B3, hint, undo, next or reset."
    UndoLast => if model.won { "Solved. Type next for another puzzle." } else { "Nothing to undo." }
    Hint => if model.won { "Solved. Type next for another puzzle." } else { "No hint needed." }
    Reset => "Already a fresh puzzle."
    Mark(cell, _mark) => mark_feedback(model, cell)
    Cycle(cell) => mark_feedback(model, cell)
    NewPuzzle => ""
    NextPuzzle => ""
}

mark_feedback : Model, U64 -> Str
mark_feedback = |model, cell| {
    if model.won {
        "Solved. Type next for another puzzle."
    } else if clue_at(model, cell) > 0 {
        "${cell_name(cell)} holds a number and stays white."
    } else {
        "That mark is already there."
    }
}

apply : Model, Command -> Model
apply = |model, command| match command {
    Reset =>
        if List.all(model.marks, |m| m == 0) and model.moves == 0 and model.hints == 0 and !model.won {
            model
        } else {
            fresh = puzzle_model(model.seed, model.puzzle)
            { ..fresh, message: "Puzzle reset. Score ${score(fresh).to_str()}." }
        }
    NewPuzzle => {
        fresh = puzzle_model(model.seed, Rng.step(model.puzzle))
        { ..fresh, message: "New puzzle." }
    }
    NextPuzzle => {
        fresh = puzzle_model(model.seed, Rng.step(model.puzzle))
        { ..fresh, message: "Next puzzle." }
    }
    Hint => hint(model)
    Mark(cell, mark) => set_mark(model, cell, mark)
    Cycle(cell) => set_mark(model, cell, (mark_at(model, cell) + 1) % 3)
    UndoLast =>
        if model.won {
            model
        } else {
            match List.last(model.undo) {
                Ok(entry) => {
                    marks = RocList.replace_at(model.marks, entry.cell, entry.mark)
                    { ..model, marks: marks, undo: List.drop_last(model.undo, 1), message: "Undid the change to ${cell_name(entry.cell)}." }
                }
                Err(_) => model
            }
        }
    Invalid => model
}

shade_at : Model, U64 -> Bool
shade_at = |model, c| List.get(model.shade, c) ?? Bool.False

## The first cell a hint fixes, in reading order within each kind: a wrongly
## shaded cell is cleared, then a missing shaded cell is shaded, then an
## unknown white cell is kept. no_cell when there is nothing to fix.
hint_target : Model -> { cell : U64, mark : U8 }
hint_target = |model| {
    wrong = List.keep_if(all_cells, |c| mark_at(model, c) == 1 and !shade_at(model, c))
    missing = List.keep_if(all_cells, |c| shade_at(model, c) and mark_at(model, c) != 1)
    unknown = List.keep_if(all_cells, |c| !shade_at(model, c) and clue_at(model, c) == 0 and mark_at(model, c) == 0)
    match List.first(wrong) {
        Ok(c) => { cell: c, mark: 0 }
        Err(_) =>
            match List.first(missing) {
                Ok(c) => { cell: c, mark: 1 }
                Err(_) =>
                    match List.first(unknown) {
                        Ok(c) => { cell: c, mark: 2 }
                        Err(_) => { cell: no_cell, mark: 0 }
                    }
            }
    }
}

## A hint applies the fixing mark itself, counts as a move, and costs
## hint_cost points for good: undoing the mark does not refund it.
hint : Model -> Model
hint = |model| {
    target = hint_target(model)
    if model.won or target.cell == no_cell {
        model
    } else {
        marked = set_mark({ ..model, hints: model.hints + 1 }, target.cell, target.mark)
        if marked.won {
            { ..marked, message: "${marked.message} Hint cost ${hint_cost.to_str()}." }
        } else {
            what = if target.mark == 1 { "is shaded" } else if target.mark == 2 { "stays white" } else { "is not shaded (cleared)" }
            warnings = warning_text(marked)
            tail = if warnings == "" { "" } else { " Warning: ${warnings}." }
            { ..marked, message: "Hint (-${hint_cost.to_str()}): ${cell_name(target.cell)} ${what}. Score ${score(marked).to_str()}.${tail}" }
        }
    }
}

## Marks a cell as unknown (0), shaded (1) or kept white (2), unless the puzzle
## is solved, the cell holds a number or it already holds that mark.
set_mark : Model, U64, U8 -> Model
set_mark = |model, cell, mark| {
    old = mark_at(model, cell)
    if model.won or clue_at(model, cell) > 0 or old == mark {
        model
    } else {
        marked = { ..model, marks: RocList.replace_at(model.marks, cell, mark), undo: List.append(model.undo, { cell: cell, mark: old }), moves: model.moves + 1 }
        if solved(marked) {
            won = { ..marked, won: Bool.True }
            { ..won, message: "Solved in ${won.moves.to_str()} moves. Score ${score(won).to_str()}. Type next for another puzzle." }
        } else {
            base = if mark == 1 { "${cell_name(cell)} is shaded." } else if mark == 2 { "${cell_name(cell)} is kept white." } else { "Cleared ${cell_name(cell)}." }
            warnings = warning_text(marked)
            if warnings == "" {
                { ..marked, message: base }
            } else {
                { ..marked, message: "${base} Warning: ${warnings}." }
            }
        }
    }
}

mark_word : U8 -> Str
mark_word = |mark| if mark == 1 { "shade" } else if mark == 2 { "keep" } else { "clear" }

canonical : Model, Command -> Str
canonical = |next, command| match command {
    Reset => "reset"
    NewPuzzle => "new"
    NextPuzzle => "next"
    Hint => "hint"
    Mark(cell, _mark) => "${mark_word(mark_at(next, cell))} ${cell_name(cell)}"
    Cycle(cell) => "${mark_word(mark_at(next, cell))} ${cell_name(cell)}"
    UndoLast => "undo"
    Invalid => ""
}

cell_name : U64 -> Str
cell_name = |cell| {
    letter = bytes_to_str([(cell / side + 65).to_u8_wrap()], "?")
    "${letter}${(cell % side + 1).to_str()}"
}

## A cell name such as b3: row letter a-g, then column 1-7.
parse_cell : Str -> U64
parse_cell = |word| {
    bytes = Str.to_utf8(word)
    letter = List.get(bytes, 0) ?? 0
    digit = List.get(bytes, 1) ?? 0
    if List.len(bytes) == 2 and letter >= 97 and letter <= 103 and digit >= 49 and digit <= 55 {
        (letter - 97).to_u64() * side + (digit - 49).to_u64()
    } else {
        no_cell
    }
}

## clear, shade or keep as 0, 1 or 2, and 3 for any other word.
mark_code : Str -> U8
mark_code = |word| if word == "clear" { 0 } else if word == "shade" { 1 } else if word == "keep" { 2 } else { 3 }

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
        if Str.starts_with(text, "{") {
            event(raw)
        } else if text == "reset" {
            Reset
        } else if text == "new" {
            NewPuzzle
        } else if text == "next" {
            NextPuzzle
        } else if text == "hint" {
            Hint
        } else if text == "undo" {
            UndoLast
        } else if count == 1 and parse_cell(first) != no_cell {
            Cycle(parse_cell(first))
        } else if count == 2 and mark_code(first) <= 2 and parse_cell(second) != no_cell {
            Mark(parse_cell(second), mark_code(first))
        } else {
            Invalid
        }
    }
}

## A primary click on a cell of the text view cycles its mark.
event : Str -> Command
event = |raw| match RocJson.decode(raw) {
    Ok(doc) => {
        tap = Pointer.read(doc)
        valid = tap.release and tap.button == "primary" and tap.is_click
        x = tap.x
        y = tap.y
        if valid and x >= 3 and y >= 1 and (x - 3) / 3 < side and y - 1 < side {
            Cycle((y - 1) * side + (x - 3) / 3)
        } else {
            Invalid
        }
    }
    Err(_) => Invalid
}

# --- views and records ---------------------------------------------------------------

pad2 : U64 -> Str
pad2 = |n| if n < 10 { " ${n.to_str()}" } else { n.to_str() }

## Three characters per cell: a number with ! when it sees too few, ## for a
## shaded cell with ! when it touches another, o kept white, or a dot.
cell_text : Model, U64 -> Str
cell_text = |model, c| {
    clue = clue_at(model, c)
    mark = mark_at(model, c)
    if clue > 0 {
        flag = if short(model, c) { "!" } else { " " }
        "${flag}${pad2(clue)}"
    } else if mark == 1 {
        if touches(model, c) { "!##" } else { " ##" }
    } else if mark == 2 {
        "  o"
    } else {
        "  ."
    }
}

grid_lines : Model -> List(Str)
grid_lines = |model| {
    header = "   ${Str.join_with(List.map(lines, |col| "  ${(col + 1).to_str()}"), "")}"
    rows = List.map(lines, |row| {
        letter = bytes_to_str([(row + 65).to_u8_wrap()], "?")
        "${letter}  ${Str.join_with(List.map(lines, |col| cell_text(model, row * side + col)), "")}"
    })
    List.concat([header], rows)
}

status_line : Model -> Str
status_line = |model| "Score ${score(model).to_str()} · Shaded ${shaded_count(model).to_str()} · Clues off ${clues_off(model).to_str()} · Touching ${touching(model).to_str()} · White parts ${white_parts(model).to_str()} · Hints ${model.hints.to_str()} · Moves ${model.moves.to_str()}"

view : Model -> Str
view = |model| {
    state = if model.won { "solved" } else { "solving" }
    title = "KUROMASU 7x7  seed=${model.seed.to_str()}  puzzle ${model.puzzle.to_str()}  ${state}"
    "${title}\n${Str.join_with(grid_lines(model), "\n")}\n${status_line(model)}\n${model.message}\n${goal_line}\n${buttons_line}\n${help_line}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## A deterministic digest of the puzzle and the player's marks.
hash : Model -> U64
hash = |model| {
    won_flag = if model.won { 1 } else { 0 }
    words = List.append(model.marks, won_flag)
    List.fold(words, Rng.step(U64.bitwise_xor(model.puzzle, 1442695040888963407)), |h, w| Rng.step(U64.bitwise_xor(h, w.to_u64())))
}

clue_text : Model -> Str
clue_text = |model| Str.join_with(List.map(model.clues, |n| n.to_str()), ",")

## Public records hold the numbers and the player's marks, never the hidden shading.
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
id_scale_json_u64_all = |id_ce_rem, id_ce_needle, id_ce_diff, id_ce_acc|
    match Str.split_first(id_ce_rem, id_ce_needle) {
        Err(_) => "${id_ce_acc}${id_ce_rem}"
        Ok(id_ce_parts) => {
            id_ce_after = Str.trim_start(id_ce_parts.after)
            id_ce_bytes = Str.to_utf8(id_ce_after)
            id_ce_parsed = id_scan_u64_digits(id_ce_bytes, 0, 0)
            if id_ce_parsed.digits == 0 {
                id_scale_json_u64_all(id_ce_parts.after, id_ce_needle, id_ce_diff, "${id_ce_acc}${id_ce_parts.before}${id_ce_needle}")
            } else {
                id_ce_scaled = Cohort.difficulty_score_bonus(id_ce_parsed.value, id_ce_diff)
                id_ce_rest = match Str.from_utf8(List.drop_first(id_ce_bytes, id_ce_parsed.digits)) {
                    Ok(id_ce_s) => id_ce_s
                    Err(_) => ""
                }
                id_scale_json_u64_all(id_ce_rest, id_ce_needle, id_ce_diff, "${id_ce_acc}${id_ce_parts.before}${id_ce_needle}${U64.to_str(id_ce_scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                id_ce_digit = (b - 48).to_u64()
                id_ce_next = if acc > 1844674407370955160 { acc } else { acc * 10 + id_ce_digit }
                id_scan_u64_digits(bytes, idx + 1, id_ce_next)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |model| {
    outcome = if model.won { "won" } else { "in_progress" }
    cells = Str.join_with(List.map(model.marks, |m| if m == 1 { "#" } else if m == 2 { "o" } else { "." }), "")
    RocJson.encode_or(RocJson.Object([
        { key: "app_id", value: RocJson.String("kuromasu") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "puzzle", value: RocJson.String(model.puzzle.to_str()) },
        { key: "clues", value: RocJson.String(clue_text(model)) },
        { key: "cells", value: RocJson.String(cells) },
        { key: "shaded", value: RocJson.Number(shaded_count(model).to_str()) },
        { key: "clues_off", value: RocJson.Number(clues_off(model).to_str()) },
        { key: "touching", value: RocJson.Number(touching(model).to_str()) },
        { key: "white_parts", value: RocJson.Number(white_parts(model).to_str()) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "board", value: RocJson.String(Str.join_with(grid_lines(model), "\n")) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "history_length", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("kuromasu") },
            { key: "result_kind", value: RocJson.String("puzzle") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome) },
            { key: "summary", value: RocJson.String("${shaded_count(model).to_str()} shaded cells, ${model.moves.to_str()} moves, score ${score(model).to_str()}") },
        ]) },
    ]), "{}")
}

## Canonical complete state: the seed and every accepted command, plus the
## hash, which must agree with a replay of the commands, and the message.
## The message is stored because refused-command feedback changes only the
## message and is never recorded in the history, so replaying the history
## alone cannot reproduce it; every other field (marks, moves, hints, undo
## stack, won) is rebuilt exactly by the replay.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |id_ce_raw, id_ce_difficulty| {
    id_ce_d = Cohort.normalize_difficulty(id_ce_difficulty)
    if id_ce_d == "normal" {
        id_ce_raw
    } else {
        id_ce_trimmed = Str.trim(id_ce_raw)
        if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
            if Str.contains(id_ce_trimmed, "\"difficulty\":") {
                id_ce_raw
            } else {
                id_ce_prefix = Str.drop_suffix(id_ce_trimmed, "}")
                id_ce_sep = if Str.trim(id_ce_prefix) == "{" { "" } else { "," }
                "${id_ce_prefix}${id_ce_sep}\"difficulty\":\"${id_ce_d}\"}"
            }
        } else if Str.contains(id_ce_raw, "|diff=") {
            id_ce_raw
        } else {
            "${id_ce_raw}|diff=${id_ce_d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |id_ce_raw| {
    id_ce_trimmed = Str.trim(id_ce_raw)
    if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
        match Str.split_last(id_ce_trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(id_ce_val) => Cohort.normalize_difficulty(id_ce_val.before)
                }
        }
    } else {
        match Str.split_last(id_ce_raw, "|diff=") {
            Err(_) => "normal"
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(id_ce_parts.after)
                    Ok(id_ce_val) => Cohort.normalize_difficulty(id_ce_val.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |id_ce_raw| {
    id_ce_trimmed = Str.trim(id_ce_raw)
    if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
        match Str.split_last(id_ce_trimmed, ",\"difficulty\":\"") {
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "\"") {
                    Ok(id_ce_rest) => if id_ce_rest.after == "}" { "${id_ce_parts.before}}" } else { id_ce_raw }
                    Err(_) => id_ce_raw
                }
            Err(_) =>
                match Str.split_last(id_ce_trimmed, "{\"difficulty\":\"") {
                    Ok(id_ce_parts) =>
                        if id_ce_parts.before == "" {
                            match Str.split_first(id_ce_parts.after, "\"") {
                                Ok(id_ce_rest) => if id_ce_rest.after == "}" { "{}" } else { id_ce_raw }
                                Err(_) => id_ce_raw
                            }
                        } else {
                            id_ce_raw
                        }
                    Err(_) => id_ce_raw
                }
        }
    } else {
        match Str.split_last(id_ce_raw, "|diff=") {
            Err(_) => id_ce_raw
            Ok(id_ce_parts) => id_ce_parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "version", value: RocJson.Number("1") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "history", value: RocJson.from_strings(model.history) },
    { key: "hash", value: RocJson.String(hash(model).to_str()) },
    { key: "message", value: RocJson.String(model.message) },
]), "{}")

## Replay the saved history from the seed and refuse tampering: every step
## must be accepted under its canonical form (so the rebuilt history equals
## the saved one) and the replay hash must match the saved hash. The saved
## message then replaces the replayed one; snapshots written before the
## message field existed have none and keep the replayed message. Any parse,
## validation, replay or hash failure restores a fresh seed-zero game.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        well_formed = RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed")
        if !well_formed {
            init(0)
        } else {
            seed = RocJson.get_number_u64_or(doc, "seed", 0)
            history = RocJson.get_strings_or(doc, "history", [])
            rebuilt = List.fold(history, init(seed), |m, line| update(m, 0, line))
            if rebuilt.history == history and RocJson.get_string_or(doc, "hash", "") == hash(rebuilt).to_str() {
                { ..rebuilt, message: RocJson.get_string_or(doc, "message", rebuilt.message) }
            } else {
                init(0)
            }
        }
    }
    Err(_) => init(0)
}

# --- small helpers -------------------------------------------------------------------

list_empty = |items| List.len(items) == 0

bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
lower_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }), "")


# --- tests -------------------------------------------------------------------------

play : U64, List(Str) -> Model
play = |seed, commands| List.fold(commands, init(seed), |m, command| update(m, 0, command))

## Every cell of the hidden shading, shaded in reading order.
solve_commands : Model -> List(Str)
solve_commands = |model| List.map(List.keep_if(all_cells, |c| List.get(model.shade, c) ?? Bool.False), |c| "shade ${cell_name(c)}")

shade_text : Model -> Str
shade_text = |model| Str.join_with(List.map(model.shade, |s| if s { "#" } else { "." }), "")

## List.set reports an index out of range; every index here is in range.

expect clue_text(init(0)) == "0,0,0,4,0,0,0,0,0,0,0,0,0,0,2,0,0,0,5,0,6,0,7,0,5,0,0,4,0,0,0,4,0,0,0,0,0,0,0,0,0,0,0,0,5,0,0,0,0"
expect shade_text(init(0)) == "....#..#..#..#..#....#...#....#..#..#.#..#....#.."
expect clue_text(init(7)) == "0,0,0,0,0,0,0,3,5,0,0,0,0,0,0,0,9,0,12,0,7,0,0,4,0,0,4,0,8,0,0,0,0,0,9,0,3,0,0,0,0,0,3,5,3,0,9,0,0"
expect shade_text(init(7)) == "#.#...#...#.#.#.......#.#..#.......#.#..#....#..."

# Every seeded deal has exactly one answer, the hidden shading, found within budget.
expect List.all([0, 7, 42], |seed| {
    m = init(seed)
    result = solve(m.clues, 2)
    !result.over and result.found == [m.shade]
})

# Shading the hidden cells wins.
expect List.all([0, 7, 42], |seed| play(seed, solve_commands(init(seed))).won)

expect sight(24, |_k| Bool.True) == 13 and sight(0, |k| k != 2 and k != 14) == 3

expect hash(init(0)) == 7977259229271556101 and status_line(init(0)) == "Score 0 · Shaded 0 · Clues off 9 · Touching 0 · White parts 1 · Hints 0 · Moves 0"

expect {
    m = play(0, solve_commands(init(0)))
    m.won and m.moves == 13 and score(m) == 1874 and m.message == "Solved in 13 moves. Score 1874. Type next for another puzzle." and hash(m) == 12611323117471757329 and List.len(m.history) == 13 and update(m, 0, "keep a1").message == "Solved. Type next for another puzzle." and update(m, 0, "undo").message == "Solved. Type next for another puzzle." and update(m, 0, "hint").history == m.history
}

expect {
    click = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":7,\"y\":3}"
    m = play(0, ["b3", "b3", "shade a1", "keep a2", "undo", "clear a1", click])
    m.history == ["shade B3", "keep B3", "shade A1", "keep A2", "undo", "clear A1", "shade C2"] and m.message == "C2 is shaded." and hash(m) == 17007642373737287522
}

expect {
    m = play(0, ["shade a2", "shade b1", "shade f6", "shade f7"])
    touching(m) == 1 and white_parts(m) == 2 and shaded_count(m) == 4 and clues_off(m) == 9 and hash(m) == 10277766061864954244 and !m.won
}

expect {
    m = play(0, ["new"])
    reset = update(play(0, ["new", "shade a1", "hint"]), 0, "reset")
    m.puzzle == 8748534153485358512 and clue_text(m) == "0,0,0,0,0,5,0,0,0,0,0,12,0,0,3,0,8,0,0,9,9,0,0,0,0,0,7,0,0,9,0,7,0,0,10,0,0,0,3,0,0,0,0,6,0,0,0,0,0" and shade_text(m) == "#.#.#.#........#........#...#........#..#....#..#" and hash(m) == 12767368255588485592 and m.history == ["new"] and reset.puzzle == m.puzzle and reset.seed == 0 and shaded_count(reset) == 0 and reset.moves == 0 and reset.hints == 0 and reset.history == ["new", "shade A1", "hint", "reset"] and restore(snapshot(reset)) == reset
}

expect {
    rows = grid_lines(play(0, ["shade b3", "keep a2", "shade d6", "shade a3", "shade a5", "shade b4"]))
    rows == ["     1  2  3  4  5  6  7", "A    .  o!##! 4 ##  .  .", "B    .  .!##!##  .  .  .", "C    2  .  .  .  5  .  6", "D    .  7  .  5  . ##  4", "E    .  .  .  4  .  .  .", "F    .  .  .  .  .  .  .", "G    .  .  5  .  .  .  ."]
}

# The public records never carry the hidden shading.
expect {
    text = records(init(0))
    !Str.contains(text, shade_text(init(0))) and Str.contains(text, "\"cells\":\".................................................\"") and Str.contains(text, "\"clues_off\":9") and Str.contains(text, "\"score\":0") and Str.contains(text, "\"hints\":0")
}

# Snapshots replay to the same grid and refuse tampering.
expect {
    m = play(3, ["shade a1", "b2", "b2", "undo", "new", "a2", "keep g7", "keep g6"])
    text = snapshot(m)
    forged = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("3") },
        { key: "history", value: RocJson.from_strings(m.history) },
        { key: "hash", value: RocJson.String("1") },
    ]), "{}")
    m.history == ["shade A1", "shade B2", "keep B2", "undo", "new", "shade A2", "keep G7"] and hash(m) == 18301105213669492941 and restore(text) == m and restore(forged) == init(0) and restore("{}") == init(0)
}

# Rejected commands, numbered cells included, change no board, move or
# history; they only explain themselves in the message.
expect {
    m = init(0)
    List.all(["", "h1", "a8", "shade", "paint a1", "shade a1 b1", "undo", "reset", "fly", "clear a1", "shade a4", "a4", "keep c1", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":2,\"y\":1}"], |bad| {
        n = update(m, 0, bad)
        n.marks == m.marks and n.history == m.history and n.moves == m.moves and !n.won and n.message != m.message
    }) and update(m, 0, "fly").message == "Not a command. Try shade B3, keep B3, hint, undo, next or reset." and update(m, 0, "undo").message == "Nothing to undo." and update(m, 0, "shade a4").message == "A4 holds a number and stays white." and update(m, 0, "reset").message == "Already a fresh puzzle."
}

# A hint shades the first missing shaded cell, costs 150 and is recorded.
expect {
    m = play(0, ["hint"])
    m.hints == 1 and m.moves == 1 and mark_at(m, 4) == 1 and m.history == ["hint"] and score(m) == -152 and m.message == "Hint (-150): A5 is shaded. Score -152." and restore(snapshot(m)) == m
}

# A hint first clears a wrongly shaded cell; undoing a hint keeps the cost.
expect {
    m = play(0, ["shade a1", "hint"])
    mark_at(m, 0) == 0 and m.hints == 1 and m.history == ["shade A1", "hint"]
        and play(0, ["hint", "undo"]).hints == 1 and score(play(0, ["hint", "undo"])) == -152
}

# Hints alone play seed 0 to completion: 13 shaded cells, then the win.
expect {
    m = play(0, List.repeat("hint", 13))
    m.won and m.hints == 13 and m.moves == 13 and score(m) == -76 and restore(snapshot(m)) == m
}

# Next after a win deals the following puzzle fresh; next also works mid-game.
expect {
    m = play(0, List.concat(solve_commands(init(0)), ["next"]))
    !m.won and m.puzzle == 8748534153485358512 and m.moves == 0 and m.hints == 0 and shaded_count(m) == 0 and m.message == "Next puzzle." and List.last(m.history) == Ok("next") and restore(snapshot(m)) == m and play(0, ["shade a1", "next"]).puzzle == m.puzzle
}

# Mistakes are named as they happen and priced into the live score. The
# short-clue marks also isolate C1, so its score pays for the extra white
# piece as well as the short number: -75 - 50 - 3 * 2 = -131.
expect {
    touching_pair = play(0, ["shade a1", "shade a2"])
    short_clue = play(0, ["shade b1", "shade d1", "shade c2"])
    Str.contains(touching_pair.message, "Warning: shaded cells touch") and score(touching_pair) == -79
        and Str.contains(short_clue.message, "Warning: a number sees too few white cells") and score(short_clue) == -131
}

# The view carries the score, the goal and the button row.
expect {
    text = view(init(0))
    Str.contains(text, "Score 0") and Str.contains(text, goal_line) and Str.contains(text, "[Hint] [Undo] [Next] [Reset]") and Str.contains(text, "hint (-150)")
}

# A snapshot written before score, hint and next existed still restores:
# same version-1 history format and the same hash over marks and win.
expect {
    old = "{\"version\":1,\"seed\":3,\"history\":[\"shade A1\",\"shade B2\",\"keep B2\",\"undo\",\"new\",\"shade A2\",\"keep G7\"],\"hash\":\"18301105213669492941\"}"
    restore(old) == play(3, ["shade a1", "b2", "b2", "undo", "new", "a2", "keep g7"])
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
    id_ce_sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(id_ce_sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(id_ce_sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(id_ce_sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
