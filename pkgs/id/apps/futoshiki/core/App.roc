import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocList
import lib.RocText
import kit.Panel

## futoshiki: 5x5 Futoshiki with seeded deals that each have one solution.
##
## Pure and deterministic: the seed picks a puzzle from the bank and one of
## sixteen ways to show it (the eight rotations and reflections, each with
## the digits as they are or turned around, 1 for 5 and 2 for 4, which turns
## every sign around too). Each bank puzzle has exactly one solution, checked
## when the bank was built and again by the tests below.
##
## - Fill every cell with a digit from 1 to 5 so that each row and each
##   column holds each digit once.
## - A sign between two cells says which of them holds the larger digit.
## - Given digits stay fixed. Pencil marks note the digits a cell might hold.
## - A placement that breaks a rule is allowed and shown as a conflict; the
##   puzzle is solved when every cell is filled and nothing conflicts.
## - Illegal commands (a given cell, a digit out of range, any change after
##   the puzzle is solved) are refused with a reason and change nothing.

Pair : { big : U64, small : U64 }

Puzzle : { clues : List(Str), solution : Str }

Model : {
    seed : U64,
    puzzle : U64,
    transform : U64,
    givens : List(U64),
    solution : List(U64),
    greater : List(Pair),
    cells : List(U64),
    pencils : List(U64),
    moves : U64,
    hints : U64,
    history : List(Str),
    journal : List(Str),
    steps : U64,
    last_msg : Str,
}

App := {}.{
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
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

size : U64
size = 5

cell_count : U64
cell_count = 25

max_seed : U64
max_seed = 1000000

max_journal : U64
max_journal = 200

## ---- puzzle bank -----------------------------------------------------------

## Each puzzle is nine lines: rows of cells (`.` empty, or a given digit)
## with `<` or `>` between neighbours, and lines between the rows with `v`
## (the upper cell is larger) or `^` (the lower cell is larger) under a
## cell. Every puzzle was made from a random Latin square by dropping
## givens and then signs while an exhaustive search still found exactly one
## solution.
bank : List(Puzzle)
bank = [
    { clues: [".>. . . .", "  v v    ", ". . . . .", "      ^  ", ". . . .<.", "         ", ".<. .<. .", "        ^", ". .<.>.<."], solution: "3245151324132454513224513" },
    { clues: [". . . . .", "  ^   ^  ", ". .<. .<.", "         ", ". . . . .", "  ^ v   v", ". . . . .", "^        ", ". .<.>. ."], solution: "4321514523213543514252431" },
    { clues: [".>. . . .", "        v", ". . .>. .", "^   ^    ", ". . . . .", "^ v ^    ", ". . . . .", "         ", ". . .<. ."], solution: "3124515324234514251354132" },
    { clues: [". . . . .", "  v      ", ". . . .>.", "  ^   ^  ", ". . .>. .", "         ", ". . . .>.", "  ^      ", ". .<. . ."], solution: "2514353421145323125442315" },
    { clues: [". . .>.<.", "      v  ", ".<. . .>.", "    ^    ", ". . . . .", "         ", ".>. . . .", "         ", ". .<. . ."], solution: "1243545321245135314231254" },
    { clues: [".>. . . .", "  v v   ^", ". . . . .", "    v    ", ". .<. . .", "        ^", ". . .>. .", "^ ^      ", ". . . . ."], solution: "4352112453512342431535142" },
    { clues: [".>. . . .", "v        ", ".>. . . .", "    ^    ", ".>. . . .", "    ^    ", ". . . . .", "v        ", ". .<.<. ."], solution: "4152332145542312531413452" },
    { clues: [". .<. . .", "      ^ v", ".>. . . .", "        ^", ". .<. . .", "        ^", ". . . . .", "    v    ", ". . .>. ."], solution: "2451353142312541243545321" },
    { clues: [". . . . .", "v       ^", ".>.>. . .", "      v  ", ".<.<. . .", "      v  ", ".>. . . .", "    v   v", ". . .<.>."], solution: "5341232154245314132515243" },
    { clues: [". . . . .", "         ", ". . . .<.", "  v      ", ". . . . .", "^ v     ^", ".<. . . .", "        ^", ". . .>. ."], solution: "5234145213145322315431425" },
]

## ---- deal --------------------------------------------------------------------

init : U64 -> Model
init = |seed| deal(norm_seed(seed))

## Seeds run from 1 to 1000000; any seed maps onto one of them.
norm_seed : U64 -> U64
norm_seed = |seed| if seed == 0 { 1 } else { (seed - 1) % max_seed + 1 }

## The seed picks the puzzle and how it is shown.
deal : U64 -> Model
deal = |seed| {
    puzzle = seed % List.len(bank)
    transform = (seed / List.len(bank)) % 16
    fresh = setup(seed, puzzle, transform)
    logged = log(fresh, "puzzle ${U64.to_str(puzzle + 1)} view ${U64.to_str(transform + 1)}")
    { ..logged, last_msg: "NEW puzzle ${U64.to_str(puzzle + 1)}, view ${U64.to_str(transform + 1)}" }
}

setup : U64, U64, U64 -> Model
setup = |seed, puzzle, transform| {
    base = List.get(bank, puzzle) ?? { clues: [], solution: "" }
    givens = shown(read_givens(base.clues), transform)
    {
        seed: seed,
        puzzle: puzzle,
        transform: transform,
        givens: givens,
        solution: shown(digits_of(base.solution), transform),
        greater: shown_pairs(read_pairs(base.clues), transform),
        cells: givens,
        pencils: List.map(RocList.indices(cell_count), |_| 0),
        moves: 0,
        hints: 0,
        history: [],
        journal: [],
        steps: 0,
        last_msg: "",
    }
}

## The given digits of a bank puzzle, 0 for an empty cell.
read_givens : List(Str) -> List(U64)
read_givens = |clues| List.map(RocList.indices(cell_count), |i| digit_value(byte_at(clues, (i / size) * 2, (i % size) * 2)))

## The signs of a bank puzzle as pairs of cells, larger first.
read_pairs : List(Str) -> List(Pair)
read_pairs = |clues| {
    across = List.fold(RocList.indices(cell_count), [], |acc, i| {
        r = i / size
        c = i % size
        b = byte_at(clues, r * 2, c * 2 + 1)
        if c == size - 1 {
            acc
        } else if b == 62 {
            List.append(acc, { big: i, small: i + 1 })
        } else if b == 60 {
            List.append(acc, { big: i + 1, small: i })
        } else {
            acc
        }
    })
    List.fold(RocList.indices(cell_count), across, |acc, i| {
        r = i / size
        c = i % size
        b = byte_at(clues, r * 2 + 1, c * 2)
        if r == size - 1 {
            acc
        } else if b == 118 {
            List.append(acc, { big: i, small: i + size })
        } else if b == 94 {
            List.append(acc, { big: i + size, small: i })
        } else {
            acc
        }
    })
}

byte_at : List(Str), U64, U64 -> U8
byte_at = |lines, row, col| List.get(Str.to_utf8(List.get(lines, row) ?? ""), col) ?? 32

digit_value : U8 -> U64
digit_value = |b| if b >= 49 and b <= 53 { (b - 48).to_u64() } else { 0 }

digits_of : Str -> List(U64)
digits_of = |text| List.map(Str.to_utf8(text), digit_value)

## The source cell shown at cell `j` under symmetry `t` (0 to 7).
source_cell : U64, U64 -> U64
source_cell = |j, t| {
    r = j / size
    c = j % size
    last = size - 1
    src =
        if t == 1 {
            { r: c, c: last - r }
        } else if t == 2 {
            { r: last - r, c: last - c }
        } else if t == 3 {
            { r: last - c, c: r }
        } else if t == 4 {
            { r: r, c: last - c }
        } else if t == 5 {
            { r: last - r, c: c }
        } else if t == 6 {
            { r: c, c: r }
        } else if t == 7 {
            { r: last - c, c: last - r }
        } else {
            { r: r, c: c }
        }
    src.r * size + src.c
}

## The cell where source cell `i` is shown under symmetry `t`.
shown_cell : U64, U64 -> U64
shown_cell = |i, t| List.fold(RocList.indices(cell_count), 0, |found, j| if source_cell(j, t) == i { j } else { found })

## A digit grid under transform `t`: symmetry `t % 8`, and from 8 up each
## digit d turned into 6 - d.
shown : List(U64), U64 -> List(U64)
shown = |grid, t| List.map(RocList.indices(cell_count), |j| {
    d = at(grid, source_cell(j, t % 8))
    if t >= 8 and d > 0 { 6 - d } else { d }
})

## The signs under transform `t`; turning the digits around turns every sign.
shown_pairs : List(Pair), U64 -> List(Pair)
shown_pairs = |pairs, t| List.map(pairs, |p| {
    big = shown_cell(p.big, t % 8)
    small = shown_cell(p.small, t % 8)
    if t >= 8 { { big: small, small: big } } else { { big: big, small: small } }
})

wants : Model -> Str
wants = |_model| "{}"

# --- Commands ------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    result = match cmd.command {
        "" => model
        "set" => handle_set(model, cmd.args)
        "s" => handle_set(model, cmd.args)
        "clear" => handle_clear(model, cmd.args)
        "pencil" => handle_pencil(model, cmd.args)
        "p" => handle_pencil(model, cmd.args)
        "hint" => handle_hint(model)
        "undo" => handle_undo(model)
        "next" => handle_next(model)
        "check" => handle_check(model)
        "new" => handle_new(model, cmd.args)
        "restart" => restarted(model)
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE futoshiki" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { result } else { { ..result, steps: result.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: set <row> <col> <digit> | clear <row> <col> | pencil <row> <col> <digit> | hint | undo | check | next | new [seed] | restart | quit. Rows and columns are 1 to 5, digits 1 to 5."

handle_new : Model, List(Str) -> Model
handle_new = |model, args| {
    seed = if List.is_empty(args) { model.seed % max_seed + 1 } else { RocText.digits_u64_or(arg(args, 0), 12, 0) }
    if seed == 0 or seed > max_seed {
        { ..model, last_msg: "ERROR: invalid_seed 1 to 1000000" }
    } else {
        deal(seed)
    }
}

restarted : Model -> Model
restarted = |model| {
    fresh = deal(model.seed)
    { ..fresh, last_msg: "RESTART ${fresh.last_msg}" }
}

## The cell named by 1-based row and column arguments, or 99.
cell_arg : List(Str) -> U64
cell_arg = |args| {
    r = RocText.digits_u64_or(arg(args, 0), 12, 0)
    c = RocText.digits_u64_or(arg(args, 1), 12, 0)
    if r >= 1 and r <= size and c >= 1 and c <= size { (r - 1) * size + c - 1 } else { 99 }
}

## Why a change to cell `i` is refused, or "".
change_refusal : Model, List(Str), U64 -> Str
change_refusal = |model, args, i| {
    if solved(model) {
        "solved"
    } else if arg(args, 1) == "" {
        "usage <row> <col>"
    } else if i == 99 {
        "invalid_cell"
    } else if at(model.givens, i) != 0 {
        "given_cell ${cell_name(i)}"
    } else {
        ""
    }
}

handle_set : Model, List(Str) -> Model
handle_set = |model, args| {
    i = cell_arg(args)
    d = RocText.digits_u64_or(arg(args, 2), 12, 0)
    refusal = change_refusal(model, args, i)
    if refusal != "" {
        { ..model, last_msg: "ERROR: ${refusal}" }
    } else if d < 1 or d > size {
        { ..model, last_msg: "ERROR: invalid_digit 1 to 5" }
    } else if at(model.cells, i) == d {
        { ..model, last_msg: "ERROR: already ${U64.to_str(d)} at ${cell_name(i)}" }
    } else {
        placed = { ..model, cells: RocList.replace_at(model.cells, i, d), moves: model.moves + 1, history: List.append(model.history, cells_text(model.cells)) }
        logged = log(placed, "${U64.to_str(placed.moves)}. ${cell_name(i)} = ${U64.to_str(d)}")
        finished(logged, "SET ${cell_name(i)} = ${U64.to_str(d)}")
    }
}

handle_clear : Model, List(Str) -> Model
handle_clear = |model, args| {
    i = cell_arg(args)
    refusal = change_refusal(model, args, i)
    if refusal != "" {
        { ..model, last_msg: "ERROR: ${refusal}" }
    } else if at(model.cells, i) == 0 {
        { ..model, last_msg: "ERROR: already_empty ${cell_name(i)}" }
    } else {
        cleared = { ..model, cells: RocList.replace_at(model.cells, i, 0), moves: model.moves + 1, history: List.append(model.history, cells_text(model.cells)) }
        logged = log(cleared, "${U64.to_str(cleared.moves)}. ${cell_name(i)} cleared")
        { ..logged, last_msg: "CLEARED ${cell_name(i)}" }
    }
}

## Pencil marks are bits 1 to 5 of a cell's mark; `pencil` toggles one.
handle_pencil : Model, List(Str) -> Model
handle_pencil = |model, args| {
    i = cell_arg(args)
    d = RocText.digits_u64_or(arg(args, 2), 12, 0)
    refusal = change_refusal(model, args, i)
    if refusal != "" {
        { ..model, last_msg: "ERROR: ${refusal}" }
    } else if d < 1 or d > size {
        { ..model, last_msg: "ERROR: invalid_digit 1 to 5" }
    } else {
        bit = pow2(d)
        marks = at(model.pencils, i)
        toggled = if U64.bitwise_and(marks, bit) == 0 { marks + bit } else { marks - bit }
        marked = { ..model, pencils: RocList.replace_at(model.pencils, i, toggled) }
        { ..marked, last_msg: "PENCIL ${cell_name(i)}: ${marks_text(toggled)}" }
    }
}

## Fill the first cell, row by row, that is empty or wrong.
handle_hint : Model -> Model
handle_hint = |model| {
    if solved(model) {
        { ..model, last_msg: "ERROR: solved" }
    } else {
        i = List.fold(RocList.indices(cell_count), 99, |found, j| if found == 99 and at(model.cells, j) != at(model.solution, j) { j } else { found })
        d = at(model.solution, i)
        hinted = { ..model, cells: RocList.replace_at(model.cells, i, d), moves: model.moves + 1, hints: model.hints + 1, history: List.append(model.history, cells_text(model.cells)) }
        logged = log(hinted, "${U64.to_str(hinted.moves)}. hint ${cell_name(i)} = ${U64.to_str(d)}")
        finished(logged, "HINT ${cell_name(i)} = ${U64.to_str(d)}")
    }
}

## Take back the last set, clear or hint (a hint taken back still counts).
handle_undo : Model -> Model
handle_undo = |model| {
    if solved(model) {
        { ..model, last_msg: "ERROR: solved_say_next" }
    } else {
        match List.last(model.history) {
            Err(_) => { ..model, last_msg: "ERROR: nothing_to_undo" }
            Ok(prev) => {
                undone = { ..model, cells: List.map(Str.to_utf8(prev), digit_value), moves: model.moves + 1, history: List.take_first(model.history, List.len(model.history) - 1) }
                logged = log(undone, "${U64.to_str(undone.moves)}. undo")
                { ..logged, last_msg: "UNDO score=${U64.to_str(score(logged))}" }
            }
        }
    }
}

## The next puzzle, once this one is solved.
handle_next : Model -> Model
handle_next = |model| if solved(model) { deal(model.seed % max_seed + 1) } else { { ..model, last_msg: "ERROR: puzzle_in_progress" } }

## Live arcade score: 100 a filled cell of your own, 50 off a conflict
## cell, 150 off a hint, 500 for the solve. Never reads the solution.
score : Model -> U64
score = |model| {
    filled = List.len(List.keep_if(RocList.indices(cell_count), |i| at(model.givens, i) == 0 and at(model.cells, i) != 0))
    gain = filled * 100 + if solved(model) { 500 } else { 0 }
    loss = List.len(conflicts(model.cells, model.greater)) * 50 + model.hints * 150
    if gain > loss { gain - loss } else { 0 }
}

grade : Model -> Str
grade = |model| if model.hints == 0 { "S" } else if model.hints <= 2 { "A" } else if model.hints <= 5 { "B" } else { "C" }

handle_check : Model -> Model
handle_check = |model| {
    bad = conflicts(model.cells, model.greater)
    if List.is_empty(bad) {
        { ..model, last_msg: "CHECK no conflicts, ${U64.to_str(empty_count(model))} cells to fill" }
    } else {
        { ..model, last_msg: "CHECK conflicts at ${Str.join_with(List.map(bad, cell_name), " ")}" }
    }
}

## The message after a change, or the solve once every cell is right.
finished : Model, Str -> Model
finished = |model, msg| {
    if solved(model) {
        logged = log(model, "solved in ${U64.to_str(model.moves)} moves")
        { ..logged, last_msg: "SOLVED in ${U64.to_str(model.moves)} moves score=${U64.to_str(score(model))} grade=${grade(model)} say next" }
    } else {
        { ..model, last_msg: msg }
    }
}

# --- Rules ---------------------------------------------------------------------

## Full and free of conflicts; with one solution, that is the solution.
solved : Model -> Bool
solved = |model| empty_count(model) == 0 and List.is_empty(conflicts(model.cells, model.greater))

empty_count : Model -> U64
empty_count = |model| List.len(List.keep_if(model.cells, |d| d == 0))

## The cells that break a rule: a digit repeated in its row or column, or a
## sign between two filled cells that does not hold.
conflicts : List(U64), List(Pair) -> List(U64)
conflicts = |cells, greater| List.keep_if(RocList.indices(cell_count), |i| {
    d = at(cells, i)
    d != 0 and (List.any(peers(i), |j| at(cells, j) == d) or List.any(greater, |p| broken(cells, p, i)))
})

## The other cells in the row and column of cell `i`.
peers : U64 -> List(U64)
peers = |i| List.keep_if(RocList.indices(cell_count), |j| j != i and (j / size == i / size or j % size == i % size))

## The sign `p` touches cell `i` and does not hold.
broken : List(U64), Pair, U64 -> Bool
broken = |cells, p, i| {
    big = at(cells, p.big)
    small = at(cells, p.small)
    (p.big == i or p.small == i) and big != 0 and small != 0 and big <= small
}

## Digit `d` can go in cell `i` given the filled cells so far.
fits : List(U64), List(Pair), U64, U64 -> Bool
fits = |cells, greater, i, d| {
    trial = RocList.replace_at(cells, i, d)
    !List.any(peers(i), |j| at(cells, j) == d) and !List.any(greater, |p| broken(trial, p, i))
}

## The number of solutions from the givens, counting no further than 2.
count_solutions : List(U64), List(Pair) -> U64
count_solutions = |givens, greater| search(givens, greater, givens, 0, 0)

search : List(U64), List(Pair), List(U64), U64, U64 -> U64
search = |givens, greater, cells, i, found| {
    if found >= 2 {
        found
    } else if i == cell_count {
        found + 1
    } else if at(givens, i) != 0 {
        search(givens, greater, cells, i + 1, found)
    } else {
        List.fold(RocList.indices(size), found, |acc, k| {
            if acc >= 2 or !fits(cells, greater, i, k + 1) {
                acc
            } else {
                search(givens, greater, RocList.replace_at(cells, i, k + 1), i + 1, acc)
            }
        })
    }
}

# --- Views ---------------------------------------------------------------------

cell_name : U64 -> Str
cell_name = |i| "r${U64.to_str(i / size + 1)}c${U64.to_str(i % size + 1)}"

marks_text : U64 -> Str
marks_text = |marks| {
    ds = List.keep_if(List.map(RocList.indices(size), |k| k + 1), |d| U64.bitwise_and(marks, pow2(d)) != 0)
    if List.is_empty(ds) { "none" } else { Str.join_with(List.map(ds, U64.to_str), " ") }
}

pow2 : U64 -> U64
pow2 = |n| List.fold(RocList.indices(n), 1, |acc, _| acc * 2)

sign_between : List(Pair), U64, U64, Str, Str -> Str
sign_between = |greater, a, b, first_big, second_big| {
    if List.any(greater, |p| p.big == a and p.small == b) {
        first_big
    } else if List.any(greater, |p| p.big == b and p.small == a) {
        second_big
    } else {
        " "
    }
}

## The grid as nine lines in the bank's own notation, filled cells as digits.
grid_lines : Model -> List(Str)
grid_lines = |model| List.fold(RocList.indices(size), [], |acc, r| {
    row = Str.join_with(List.map(RocList.indices(size), |c| {
        i = r * size + c
        d = at(model.cells, i)
        digit = if d == 0 { "." } else { U64.to_str(d) }
        if c == size - 1 { digit } else { "${digit}${sign_between(model.greater, i, i + 1, ">", "<")}" }
    }), "")
    under = Str.join_with(List.map(RocList.indices(size), |c| sign_between(model.greater, r * size + c, r * size + c + size, "v", "^")), " ")
    if r == size - 1 { List.append(acc, row) } else { List.concat(acc, [row, under]) }
})

projection : Model -> List(Str)
projection = |model| {
    bad = conflicts(model.cells, model.greater)
    marked = List.keep_if(RocList.indices(cell_count), |i| at(model.cells, i) == 0 and at(model.pencils, i) != 0)
    marks = List.map(marked, |i| "pencil ${cell_name(i)}: ${marks_text(at(model.pencils, i))}")
    conflict_line = if List.is_empty(bad) { "conflicts: none" } else { "conflicts: ${Str.join_with(List.map(bad, cell_name), " ")}" }
    List.concat(List.concat(List.append(grid_lines(model), conflict_line), marks), ["[Hint] [Check] [Undo] [Next] [Restart]"])
}

status_line : Model -> Str
status_line = |model| {
    state = if solved(model) { "solved" } else { "playing" }
    "FUTOSHIKI puzzle=${U64.to_str(model.puzzle + 1)} view=${U64.to_str(model.transform + 1)} moves=${U64.to_str(model.moves)} empty=${U64.to_str(empty_count(model))} hints=${U64.to_str(model.hints)} score=${U64.to_str(score(model))} ${state}"
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    n = List.len(model.journal)
    journal = List.map(List.drop_first(model.journal, if n > 12 { n - 12 } else { 0 }), Ui.item_text)
    level = if Str.starts_with(model.last_msg, "ERROR") { "error" } else { "info" }
    root = Ui.document([
        Ui.page("Futoshiki", [
            Ui.heading(1, "Futoshiki puzzle ${U64.to_str(model.puzzle + 1)}"),
            Ui.alert(level, model.last_msg),
            Ui.panel("Grid", [Ui.list("unordered", List.map(projection(model), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("futoshiki", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Futoshiki", root, [
        Ui.action("check", "check", "Check"),
        Ui.action("hint", "hint", "Hint"),
        Ui.action("undo", "undo", "Undo"),
        Ui.action("next", "next", "Next puzzle"),
        Ui.action("restart", "restart", "Restart"),
        Ui.action("new", "new", "New puzzle"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model), model.last_msg)

# --- Records, snapshot, restore -------------------------------------------------

## Records show the grid, the marks and the conflicts, never the solution.
records : Model -> Str
records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("futoshiki") },
    { key: "puzzle", value: num(model.puzzle + 1) },
    { key: "view", value: num(model.transform + 1) },
    { key: "grid", value: RocJson.from_strings(grid_lines(model)) },
    { key: "cells", value: RocJson.String(cells_text(model.cells)) },
    { key: "givens", value: RocJson.String(cells_text(model.givens)) },
    { key: "pencils", value: RocJson.Array(List.map(model.pencils, num)) },
    { key: "conflicts", value: RocJson.Array(List.map(conflicts(model.cells, model.greater), |i| RocJson.String(cell_name(i)))) },
    { key: "moves", value: num(model.moves) },
    { key: "hints", value: num(model.hints) },
    { key: "score", value: num(score(model)) },
    { key: "solved", value: RocJson.Bool(solved(model)) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("futoshiki") },
            { key: "result_kind", value: RocJson.String("score") },
            { key: "players", value: RocJson.Array([RocJson.String("p1")]) },
            { key: "outcome", value: RocJson.String(if solved(model) { "solved" } else { "in_progress" }) },
            { key: "summary", value: RocJson.String("${U64.to_str(cell_count - empty_count(model))} of 25 cells filled in ${U64.to_str(model.moves)} moves with ${U64.to_str(model.hints)} hints") },
        ]),
    },
]), "{}")

cells_text : List(U64) -> Str
cells_text = |cells| Str.join_with(List.map(cells, |d| if d == 0 { "." } else { U64.to_str(d) }), "")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "v", value: RocJson.String("FUTOSHIKI1") },
    { key: "seed", value: num(model.seed) },
    { key: "puzzle", value: num(model.puzzle) },
    { key: "transform", value: num(model.transform) },
    { key: "cells", value: RocJson.String(cells_text(model.cells)) },
    { key: "pencils", value: RocJson.Array(List.map(model.pencils, num)) },
    { key: "moves", value: num(model.moves) },
    { key: "hints", value: num(model.hints) },
    { key: "history", value: RocJson.from_strings(model.history) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]), "{}")

## A restore rebuilds the puzzle from the bank and refuses cells that are
## not digits 1 to 5 or "." or that change a given, and pencil marks
## outside bits 1 to 5.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "FUTOSHIKI1" {
            init(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            puzzle = RocJson.get_u64_or(obj, "puzzle", 999)
            transform = RocJson.get_u64_or(obj, "transform", 999)
            cell_bytes = Str.to_utf8(RocJson.get_string_or(obj, "cells", ""))
            cells = List.map(cell_bytes, digit_value)
            pencils = List.map(RocJson.get_array_or(obj, "pencils", []), json_num)
            header_ok = seed >= 1 and seed <= max_seed and puzzle < List.len(bank) and transform < 16
            if !header_ok {
                init(0)
            } else {
                base = setup(seed, puzzle, transform)
                cells_ok = List.len(cell_bytes) == cell_count and List.all(cell_bytes, |b| b == 46 or digit_value(b) != 0)
                givens_ok = List.all(RocList.indices(cell_count), |i| at(base.givens, i) == 0 or at(base.givens, i) == at(cells, i))
                pencils_ok = List.len(pencils) == cell_count and List.all(pencils, |p| p < 64 and p % 2 == 0)
                if !cells_ok or !givens_ok or !pencils_ok {
                    init(0)
                } else {
                    {
                        ..base,
                        cells: cells,
                        pencils: pencils,
                        moves: RocJson.get_u64_or(obj, "moves", 0),
                        hints: RocJson.get_u64_or(obj, "hints", 0),
                        history: List.keep_if(RocJson.get_strings_or(obj, "history", []), |h| List.len(Str.to_utf8(h)) == cell_count and List.all(Str.to_utf8(h), |b| b == 46 or digit_value(b) != 0)),
                        journal: Panel.journal_read(obj, max_journal),
                        steps: RocJson.get_u64_or(obj, "steps", 0),
                        last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY futoshiki")),
                    }
                }
            }
        }
}

# --- Small helpers -------------------------------------------------------------

## The list with the item at `idx` replaced.

at : List(U64), U64 -> U64
at = |list, idx| List.get(list, idx) ?? 0

log : Model, Str -> Model
log = |model, line| { ..model, journal: Panel.journal_append(model.journal, line, max_journal) }

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

json_num : RocJson -> U64
json_num = |v| match RocJson.as_number(v) {
    Ok(s) => RocText.digits_u64_or(s, 12, 99)
    Err(_) => 99
}


# --- Tests ---------------------------------------------------------------------

run : Model, List(Str) -> Model
run = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

## The commands that fill every cell from the solution, row by row.
solving : Model -> List(Str)
solving = |model| List.map(RocList.indices(cell_count), |i| "set ${U64.to_str(i / size + 1)} ${U64.to_str(i % size + 1)} ${U64.to_str(at(model.solution, i))}")

all_views : List({ puzzle : U64, transform : U64 })
all_views = List.join(List.map(RocList.indices(List.len(bank)), |p| List.map(RocList.indices(16), |t| { puzzle: p, transform: t })))

# Every puzzle in every view: the solution fills the grid, breaks no rule
# and agrees with the givens.
expect List.all(all_views, |v| {
    m = setup(1, v.puzzle, v.transform)
    List.all(m.solution, |d| d >= 1 and d <= 5)
    and List.is_empty(conflicts(m.solution, m.greater))
    and List.all(RocList.indices(cell_count), |i| at(m.givens, i) == 0 or at(m.givens, i) == at(m.solution, i))
})

# Every puzzle has exactly one solution, and so do its turned and mirrored
# views.
expect List.all(RocList.indices(List.len(bank)), |p| {
    m = setup(1, p, 0)
    count_solutions(m.givens, m.greater) == 1
})

expect List.all([3, 6, 9, 15], |t| {
    m = setup(1, 4, t)
    count_solutions(m.givens, m.greater) == 1
})

# The grid reads back in the bank's own notation.
expect grid_lines(setup(1, 0, 0)) == (List.get(bank, 0) ?? { clues: [], solution: "" }).clues

# The seed picks the puzzle and the view, the same way every time.
expect {
    m = init(25)
    m.puzzle == 5
    and m.transform == 2
    and init(25) == m
    and init(0).seed == 1
    and run(m, ["new 25"]).cells == m.cells
    and run(m, ["new"]).seed == 26
    and run(m, ["new 0"]).last_msg == "ERROR: invalid_seed 1 to 1000000"
}

# Setting, clearing and pencil marks.
expect {
    m = init(3)
    a = run(m, ["set 2 3 4"])
    b = run(a, ["clear 2 3"])
    p = run(m, ["pencil 2 3 4", "p 2 3 1"])
    at(a.cells, 7) == 4
    and a.moves == 1
    and a.last_msg == "SET r2c3 = 4"
    and at(b.cells, 7) == 0
    and b.last_msg == "CLEARED r2c3"
    and at(p.pencils, 7) == 18
    and p.last_msg == "PENCIL r2c3: 1 4"
    and at(run(p, ["pencil 2 3 4"]).pencils, 7) == 2
    and List.any(projection(p), |l| l == "pencil r2c3: 1 4")
}

# Illegal commands are refused with a reason and change nothing else.
expect {
    m0 = init(3)
    sol = at(m0.solution, 0)
    m = { ..m0, givens: RocList.replace_at(m0.givens, 0, sol), cells: RocList.replace_at(m0.cells, 0, sol) }
    quiet = |r| { ..r, last_msg: "", steps: 0 }
    same = |r, msg| r.last_msg == "ERROR: ${msg}" and quiet(r) == quiet(m)
    same(run(m, ["set 1 1 2"]), "given_cell r1c1")
    and same(run(m, ["clear 1 1"]), "given_cell r1c1")
    and same(run(m, ["pencil 1 1 2"]), "given_cell r1c1")
    and same(run(m, ["set 6 1 2"]), "invalid_cell")
    and same(run(m, ["set 2"]), "usage <row> <col>")
    and same(run(m, ["set 2 2 6"]), "invalid_digit 1 to 5")
    and same(run(m, ["set 2 2"]), "invalid_digit 1 to 5")
    and same(run(m, ["clear 2 2"]), "already_empty r2c2")
    and same(run(m, ["pencil 2 2 0"]), "invalid_digit 1 to 5")
    and same(run(m, ["shuffle"]), "unknown_command shuffle")
    and run(run(m, ["set 2 2 3"]), ["set 2 2 3"]).last_msg == "ERROR: already 3 at r2c2"
}

# A repeated digit and a broken sign both show as conflicts.
expect {
    m = init(3)
    twice = run(m, ["set 1 1 1", "set 1 2 1"])
    p = List.first(m.greater) ?? { big: 0, small: 0 }
    wrong = run(m, ["set ${U64.to_str(p.big / 5 + 1)} ${U64.to_str(p.big % 5 + 1)} 1", "set ${U64.to_str(p.small / 5 + 1)} ${U64.to_str(p.small % 5 + 1)} 2"])
    conflicts(twice.cells, twice.greater) == [0, 1]
    and run(twice, ["check"]).last_msg == "CHECK conflicts at r1c1 r1c2"
    and List.len(conflicts(wrong.cells, wrong.greater)) == 2
    and run(m, ["check"]).last_msg == "CHECK no conflicts, 25 cells to fill"
}

# Filling in the solution solves the puzzle, and nothing changes after.
expect {
    m = init(7)
    done = run(m, solving(m))
    hinted = run(m, List.map(RocList.indices(cell_count), |_| "hint"))
    solved(done)
    and Str.starts_with(done.last_msg, "SOLVED in 25 moves score=")
    and run(done, ["set 1 1 1"]).last_msg == "ERROR: solved"
    and run(done, ["hint"]).last_msg == "ERROR: solved"
    and solved(hinted)
    and hinted.hints == 25
    and Str.contains(records(done), "\"outcome\":\"solved\"")
}

# Records never carry the solution.
expect {
    m = run(init(9), ["set 1 1 2", "pencil 2 2 3"])
    blind = { ..m, solution: List.map(m.solution, |_| 0) }
    records(blind) == records(m)
    and view(blind) == view(m)
    and !Str.contains(records(m), "solution")
}

# Snapshots round-trip at every step of a scripted game and the restored
# game goes on as the uninterrupted one; a restore refuses bad cells.
expect {
    start = init(13)
    script = List.concat(["set 1 1 3", "pencil 2 2 4", "set 3 3 5", "clear 1 1", "hint", "check"], solving(start))
    finish = run(start, script)
    snap = snapshot(run(start, ["set 1 1 3"]))
    List.all(RocList.indices(List.len(script) + 1), |k| {
        s = run(start, List.take_first(script, k))
        restore(snapshot(s)) == s
    })
    and run(restore(snapshot(run(start, List.take_first(script, 4)))), List.drop_first(script, 4)) == finish
    and solved(finish)
    and restore(Str.join_with(Str.split_on(snap, "\"cells\":\"3"), "\"cells\":\"x")) == init(0)
    and restore(snapshot({ ..start, pencils: RocList.replace_at(start.pencils, 0, 1) })) == init(0)
    and restore(snapshot({ ..start, puzzle: 99 })) == init(0)
    and restore("junk") == init(0)
}

# Arcade layer: live score, undo, next after the solve, button row.
expect {
    m = init(3)
    a = run(m, ["set 2 3 4"])
    u = run(a, ["undo"])
    done = run(m, solving(m))
    score(m) == 0
    and score(done) >= 500
    and u.cells == m.cells
    and run(m, ["undo"]).last_msg == "ERROR: nothing_to_undo"
    and run(m, ["next"]).last_msg == "ERROR: puzzle_in_progress"
    and run(done, ["undo"]).last_msg == "ERROR: solved_say_next"
    and run(done, ["next"]).seed == m.seed % max_seed + 1
    and List.any(projection(m), |l| l == "[Hint] [Check] [Undo] [Next] [Restart]")
    and restore(snapshot(a)) == a
}
