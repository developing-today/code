import lib.Ui
import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import kit.Panel
import primitives.Cohort

## kakuro: a cross-sum puzzle. Black clue cells give the sum of the white
## run to their right and the run below them; fill each white cell with a
## digit from 1 to 9 so that every run adds up to its clue with no digit
## repeated inside a run.
##
## Pure and deterministic: each puzzle's grid and digits come from the
## match seed and the puzzle number, never from a clock, so the same
## commands give the same puzzle on every platform.
##
## - Rows and columns count from 0 at the top-left clue corner, so white
##   cells start at row 1 and column 1. A clue cell shows its down sum, a
##   backslash, then its across sum.
## - `set <row> <col> <digit>` fills a cell and `clear <row> <col>` empties
##   it. `mark <row> <col> <digits>` toggles pencil marks; filling a cell
##   clears them.
## - `check` counts the runs that are full and right, and names the runs
##   that repeat a digit or are full with the wrong sum.
## - `hint` fills the first empty or disagreeing cell from the puzzle's
##   own digits and is counted. Any filling that meets every clue solves
##   the puzzle.
## - `next` deals the next puzzle once one is solved or failed. Later
##   puzzles allow fewer hints and, from puzzle 3, fewer strikes. A
##   `check` that names a broken run is a strike; running out of strikes
##   (or `giveup`) fails the puzzle. `reset` empties the grid but keeps
##   the hints and strikes already spent. The tally counts puzzles
##   solved, puzzles failed and hints taken. Snapshots written by the
##   first version (KAKURO-1) still replay under its original rules:
##   unlimited hints and checks that never fail the puzzle.
## - Views and records show clues, entries and pencil marks, never the
##   puzzle's own digits.

Run : { cells : List(U64), clue : U64, across : Bool, sum : U64 }

Model : {
    difficulty : Str,
    seed : U64,
    puzzle : U64,
    width : U64,
    height : U64,
    white : List(Bool),
    digits : List(U64),
    runs : List(Run),
    entries : List(U64),
    marks : List(U64),
    phase : Str,
    solved : U64,
    failed : U64,
    hints : U64,
    hints_puzzle : U64,
    mistakes : U64,
    rules : U64,
    viewer : Str,
    history : List({ entries : List(U64), marks : List(U64) }),
    moves : List(Str),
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

max_journal : U64
max_journal = 40

max_moves : U64
max_moves = 5000

viewers : List(Str)
viewers = ["p1", "spectator"]

## Grid shapes: `#` is a clue or blank cell and `.` a white cell. Every
## white cell sits in an across run and a down run of two or more.
patterns : List(List(Str))
patterns = [
    [
        "######",
        "#..#..",
        "#.....",
        "##...#",
        "#.....",
        "#..#..",
    ],
    [
        "#######",
        "#..#...",
        "#......",
        "##..#..",
        "#..#..#",
        "#......",
        "#...#..",
    ],
    [
        "#######",
        "#...#..",
        "#......",
        "#..#...",
        "##...##",
        "#......",
        "#..#...",
    ],
]

init : U64 -> Model
init = |seed| new_match(norm_seed(seed), "p1")

## A seed in 1..1000000006, so a dealt match can always be snapshotted
## and restored (seed 0 and multiples of the modulus used to deal a
## match whose snapshot restore then refused).
norm_seed : U64 -> U64
norm_seed = |seed| {
    r = seed % 1000000007
    if r == 0 { 1 } else { r }
}

new_match : U64, Str -> Model
new_match = |seed, viewer| {
    blank = {
        difficulty: "normal",
        seed: seed,
        puzzle: 0,
        width: 0,
        height: 0,
        white: [],
        digits: [],
        runs: [],
        entries: [],
        marks: [],
        phase: "solve",
        solved: 0,
        failed: 0,
        hints: 0,
        hints_puzzle: 0,
        mistakes: 0,
        rules: 2,
        viewer: viewer,
        history: [],
        moves: [],
        journal: [],
        steps: 0,
        last_msg: "",
    }
    deal(blank)
}

wants : Model -> Str
wants = |_model| "{}"

# --- Grids -----------------------------------------------------------------------

## The white cells of a pattern, row by row; the third pattern is turned on
## its diagonal.
shape : U64 -> { width : U64, height : U64, white : List(Bool) }
shape = |k| {
    rows = List.get(patterns, k % 3) ?? []
    height = List.len(rows)
    width = List.len(Str.to_utf8(List.first(rows) ?? ""))
    cells = flat_map(rows, |row| List.map(Str.to_utf8(row), |b| b == 46))
    if k % 3 == 2 {
        { width: height, height: width, white: List.map(RocList.indices(width * height), |i| bool_at(cells, (i % height) * width + i / height)) }
    } else {
        { width: width, height: height, white: cells }
    }
}

## The maximal white runs along one line of cells.
runs_in_line : List(Bool), List(U64) -> List(List(U64))
runs_in_line = |white, line| {
    walked = List.fold(line, { done: [], cur: [] }, |acc, i| {
        if bool_at(white, i) {
            { done: acc.done, cur: List.append(acc.cur, i) }
        } else if List.is_empty(acc.cur) {
            acc
        } else {
            { done: List.append(acc.done, acc.cur), cur: [] }
        }
    })
    if List.is_empty(walked.cur) { walked.done } else { List.append(walked.done, walked.cur) }
}

## Every run: across runs row by row, then down runs column by column,
## each with the clue cell before it. Sums are filled in by `deal`.
find_runs : U64, U64, List(Bool) -> List(Run)
find_runs = |width, height, white| {
    across = flat_map(RocList.indices(height), |r| List.map(runs_in_line(white, List.map(RocList.indices(width), |c| r * width + c)), |cells| { cells: cells, clue: (List.first(cells) ?? 1) - 1, across: Bool.True, sum: 0 }))
    down = flat_map(RocList.indices(width), |c| List.map(runs_in_line(white, List.map(RocList.indices(height), |r| r * width + c)), |cells| { cells: cells, clue: (List.first(cells) ?? width) - width, across: Bool.False, sum: 0 }))
    List.concat(across, down)
}

## Fill the white cells in order with digits drawn from the seed, never
## repeating a digit already in the cell's across or down run.
fill : U64, U64, List(Bool), List(Run) -> List(U64)
fill = |seed, salt, white, runs| {
    start = { digits: List.repeat(0, List.len(white)), rng: Rng.step(seed * 2654435761 + salt * 40503 + 3) }
    filled = List.fold(RocList.indices(List.len(white)), start, |acc, i| {
        if !(bool_at(white, i)) {
            acc
        } else {
            mine = List.keep_if(runs, |run| List.contains(run.cells, i))
            used = flat_map(mine, |run| List.map(run.cells, |j| at(acc.digits, j)))
            free = List.keep_if(List.map(RocList.indices(9), |d| d + 1), |d| !(List.contains(used, d)))
            next = Rng.step(acc.rng)
            pick = if List.is_empty(free) { 1 } else { List.get(free, (next / 1024) % List.len(free)) ?? 1 }
            { digits: RocList.replace_at(acc.digits, i, pick), rng: next }
        }
    })
    filled.digits
}

## The run sums for a set of digits.
with_sums : List(Run), List(U64) -> List(Run)
with_sums = |runs, digits| List.map(runs, |run| { ..run, sum: List.fold(run.cells, 0.U64, |acc, i| acc + at(digits, i)) })

## Deal the next puzzle.
deal : Model -> Model
deal = |model| {
    puzzle = model.puzzle + 1
    grid = shape(model.seed + puzzle)
    found = find_runs(grid.width, grid.height, grid.white)
    digits = fill(model.seed, puzzle, grid.white, found)
    size = grid.width * grid.height
    dealt = log(
        {
            ..model,
            puzzle: puzzle,
            width: grid.width,
            height: grid.height,
            white: grid.white,
            digits: digits,
            runs: with_sums(found, digits),
            entries: List.repeat(0, size),
            marks: List.repeat(0, size),
            history: [],
            phase: "solve",
            hints_puzzle: 0,
            mistakes: 0,
        },
        "puzzle ${U64.to_str(puzzle)}: ${U64.to_str(grid.height)} by ${U64.to_str(grid.width)}",
    )
    { ..dealt, last_msg: "DEAL puzzle ${U64.to_str(puzzle)} ${U64.to_str(grid.height)}x${U64.to_str(grid.width)} level=${U64.to_str(puzzle)} hints=${U64.to_str(hint_limit(dealt))} strikes=${U64.to_str(strike_limit(dealt))}" }
}

## Hints allowed on this puzzle: fewer as the puzzles climb.
hint_limit : Model -> U64
hint_limit = |model| if model.puzzle <= 1 { 5 } else if model.puzzle == 2 { 4 } else if model.puzzle == 3 { 3 } else { 2 }

## Broken checks allowed on this puzzle before it fails.
strike_limit : Model -> U64
strike_limit = |model| if model.puzzle <= 2 { 3 } else { 2 }

hints_left : Model -> U64
hints_left = |model| if model.hints_puzzle >= hint_limit(model) { 0 } else { hint_limit(model) - model.hints_puzzle }

# --- Command dispatch --------------------------------------------------------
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
id_raw_update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    word = unbracket(cmd.command)
    args = List.map(cmd.args, unbracket)
    next =
        if word == "" {
            model
        } else if word == "as" {
            if List.len(args) == 1 { handle_as(model, lower_str(arg(args, 0))) } else { fail(model, "usage_as_p1_or_spectator") }
        } else if word == "set" or word == "place" or word == "put" {
            if List.len(args) == 3 { act(model, Str.join_with(List.prepend(args, "set"), " ")) } else { fail(model, "usage_set_row_col_digit") }
        } else if word == "clear" or word == "erase" {
            if List.len(args) == 2 { act(model, Str.join_with(List.prepend(args, "clear"), " ")) } else { fail(model, "usage_clear_row_col") }
        } else if word == "mark" or word == "pencil" {
            if List.len(args) == 3 { act(model, Str.join_with(List.prepend(args, "mark"), " ")) } else { fail(model, "usage_mark_row_col_digits") }
        } else if word == "hint" or word == "check" or word == "undo" {
            if List.is_empty(args) { act(model, word) } else { fail(model, "usage_${word}_takes_no_args") }
        } else if word == "reset" or word == "restart" {
            if List.is_empty(args) { act(model, "reset") } else { fail(model, "usage_reset_takes_no_args") }
        } else if word == "giveup" or word == "resign" or word == "surrender" or (word == "give" and List.len(args) == 1 and lower_str(arg(args, 0)) == "up") {
            act(model, "giveup")
        } else if word == "next" and (List.is_empty(args) or (List.len(args) == 1 and lower_str(arg(args, 0)) == "puzzle")) {
            act(model, "next")
        } else if word == "new" and List.len(args) == 1 and lower_str(arg(args, 0)) == "match" {
            handle_new(model, "1")
        } else if word == "new" {
            if List.len(args) == 1 { handle_new(model, arg(args, 0)) } else { fail(model, "usage_new_seed") }
        } else if word == "help" or word == "?" {
            { ..model, last_msg: help_text }
        } else if word == "quit" {
            { ..model, last_msg: "BYE kakuro" }
        } else {
            { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
        }
    if word == "" { next } else { { ..next, steps: next.steps + 1 } }
}

## Button labels typed verbatim: "[Hint]" and "Hint" both drive hint.
## The command word arrives lowercased from the line parser. A
## multi-word label splits across words ("[Give Up]" arrives as the
## command "[give" with the argument "up]"), so a leading "[" and a
## trailing "]" are stripped independently, from the command and from
## each argument alike.
unbracket : Str -> Str
unbracket = |word| {
    bytes = Str.to_utf8(word)
    opened = if List.first(bytes) == Ok(91) { List.drop_first(bytes, 1) } else { bytes }
    closed = if List.last(opened) == Ok(93) { List.take_first(opened, List.len(opened) - 1) } else { opened }
    RocText.text_of(closed)
}

lower_str : Str -> Str
lower_str = |text| RocText.text_of(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

help_text : Str
help_text = "COMMANDS: as p1|spectator | set <row> <col> <digit> (place/put) | clear <row> <col> (erase) | mark <row> <col> <digits> (pencil) | check | hint | undo | reset (restart; keeps hints/strikes spent) | giveup (give up/resign) | next | new <seed> | quit. GOAL: every run sums to its clue with no digit repeated. DANGER: a check naming broken runs is a strike and strikes fail the puzzle; hints are limited per puzzle and undo/reset never refund hints or strikes. Rows and columns count from 0 at the top-left clue corner; a clue shows down\\across"

handle_as : Model, Str -> Model
handle_as = |model, who| {
    if List.any(viewers, |v| v == who) {
        { ..model, viewer: who, last_msg: "VIEWER ${who}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer" }
    }
}

handle_new : Model, Str -> Model
handle_new = |model, seed_text| {
    seed = RocText.digits_u64_or(seed_text, 12, 0)
    if model.viewer != "p1" {
        fail(model, "only_p1_solves")
    } else if seed == 0 {
        { ..model, last_msg: "ERROR: invalid_seed" }
    } else {
        fresh = new_match(norm_seed(seed), model.viewer)
        { ..fresh, last_msg: "NEW match ${fresh.last_msg}" }
    }
}

fail : Model, Str -> Model
fail = |model, why| { ..model, last_msg: "ERROR: ${why}" }

## One move by the solver, written the way it is kept in the move list. An
## accepted move is appended to the list, so a snapshot can replay it.
act : Model, Str -> Model
act = |model, text| {
    words = List.keep_if(Str.split_on(text, " "), |w| w != "")
    if model.viewer != "p1" {
        fail(model, "only_p1_solves")
    } else if List.len(model.moves) >= max_moves {
        fail(model, "match_too_long")
    } else {
        moved = match arg(words, 0) {
            "set" => if List.len(words) == 4 { do_set(model, arg(words, 1), arg(words, 2), arg(words, 3)) } else { fail(model, "usage_set_row_col_digit") }
            "clear" => if List.len(words) == 3 { do_set(model, arg(words, 1), arg(words, 2), "clear") } else { fail(model, "usage_clear_row_col") }
            "mark" => if List.len(words) == 4 { do_mark(model, arg(words, 1), arg(words, 2), arg(words, 3)) } else { fail(model, "usage_mark_row_col_digits") }
            "check" => if List.len(words) == 1 { do_check(model) } else { fail(model, "usage_check_takes_no_args") }
            "hint" => if List.len(words) == 1 { do_hint(model) } else { fail(model, "usage_hint_takes_no_args") }
            "undo" => if List.len(words) == 1 { do_undo(model) } else { fail(model, "usage_undo_takes_no_args") }
            "reset" => if List.len(words) == 1 { do_reset(model) } else { fail(model, "usage_reset_takes_no_args") }
            "giveup" => if List.len(words) == 1 { do_giveup(model) } else { fail(model, "usage_giveup_takes_no_args") }
            "next" => if List.len(words) == 1 { do_next(model) } else { fail(model, "usage_next_takes_no_args") }
            _ => fail(model, "unknown_move")
        }
        if Str.starts_with(moved.last_msg, "ERROR") {
            moved
        } else if arg(words, 0) == "check" or arg(words, 0) == "next" or arg(words, 0) == "undo" or arg(words, 0) == "reset" or arg(words, 0) == "giveup" {
            { ..moved, moves: List.append(model.moves, Str.join_with(words, " ")) }
        } else {
            { ..moved, moves: List.append(model.moves, Str.join_with(words, " ")), history: List.append(model.history, { entries: model.entries, marks: model.marks }) }
        }
    }
}

## The white cell at a row and column, or none.
cell_at : Model, Str, Str -> U64
cell_at = |model, row_text, col_text| {
    r = RocText.digits_u64_or(row_text, 12, 999)
    c = RocText.digits_u64_or(col_text, 12, 999)
    if r < model.height and c < model.width and bool_at(model.white, r * model.width + c) { r * model.width + c } else { 9999 }
}

spot : Model, U64 -> Str
spot = |model, i| "row ${U64.to_str(i / model.width)} col ${U64.to_str(i % model.width)}"

over_error : Model -> Str
over_error = |model| if model.phase == "failed" { "failed_say_next" } else { "solved_say_next" }

do_set : Model, Str, Str, Str -> Model
do_set = |model, row_text, col_text, digit_text| {
    i = cell_at(model, row_text, col_text)
    d = if digit_text == "clear" { 0 } else { RocText.digits_u64_or(digit_text, 12, 99) }
    if model.phase != "solve" {
        fail(model, over_error(model))
    } else if i == 9999 {
        fail(model, "not_a_white_cell")
    } else if d > 9 or (model.rules >= 2 and d == 0 and digit_text != "clear") {
        fail(model, "digit_1_to_9")
    } else if model.rules >= 2 and d == 0 and at(model.entries, i) == 0 {
        fail(model, "cell_already_empty")
    } else if model.rules >= 2 and d > 0 and at(model.entries, i) == d {
        fail(model, "already_set")
    } else {
        placed = { ..model, entries: RocList.replace_at(model.entries, i, d), marks: if d > 0 { RocList.replace_at(model.marks, i, 0) } else { model.marks } }
        said = if d == 0 { "CLEAR ${spot(model, i)}" } else { "SET ${spot(model, i)} ${U64.to_str(d)}" }
        settle(placed, said)
    }
}

## Toggle pencil marks: bit `d` of a cell's marks stands for digit `d`.
do_mark : Model, Str, Str, Str -> Model
do_mark = |model, row_text, col_text, digits_text| {
    i = cell_at(model, row_text, col_text)
    wanted = List.map(Str.to_utf8(digits_text), |b| if b >= 49 and b <= 57 { (b - 48).to_u64() } else { 0 })
    if model.phase != "solve" {
        fail(model, over_error(model))
    } else if i == 9999 {
        fail(model, "not_a_white_cell")
    } else if List.is_empty(wanted) or List.any(wanted, |d| d == 0) {
        fail(model, "digits_1_to_9")
    } else if model.rules >= 2 and List.any(wanted, |d| List.len(List.keep_if(wanted, |x| x == d)) > 1) {
        fail(model, "duplicate_mark_digit")
    } else if at(model.entries, i) > 0 {
        fail(model, "cell_is_filled")
    } else {
        bits = List.fold(wanted, at(model.marks, i), |acc, d| U64.bitwise_xor(acc, bit(d)))
        marked = { ..model, marks: RocList.replace_at(model.marks, i, bits) }
        { ..marked, last_msg: "MARK ${spot(model, i)} ${marks_text(bits)}" }
    }
}

marks_text : U64 -> Str
marks_text = |bits| {
    on = List.keep_if(List.map(RocList.indices(9), |d| d + 1), |d| (bits / bit(d)) % 2 == 1)
    if List.is_empty(on) { "none" } else { Str.join_with(List.map(on, U64.to_str), " ") }
}

## What is wrong with a run: a repeated digit, or a full run with the wrong
## sum.
run_state : Model, Run -> Str
run_state = |model, run| {
    vals = List.map(run.cells, |i| at(model.entries, i))
    filled = List.keep_if(vals, |v| v > 0)
    repeats = List.any(filled, |v| List.len(List.keep_if(filled, |x| x == v)) > 1)
    full = List.len(filled) == List.len(vals)
    total = List.fold(filled, 0.U64, |acc, v| acc + v)
    if repeats {
        "repeat"
    } else if full and total != run.sum {
        "wrong_sum"
    } else if full {
        "right"
    } else {
        "open"
    }
}

run_name : Model, Run -> Str
run_name = |model, run| {
    way = if run.across { "across" } else { "down" }
    "${way} from ${spot(model, List.first(run.cells) ?? 0)}"
}

## After a fill: solved when every run is full and right.
settle : Model, Str -> Model
settle = |model, said| {
    if List.all(model.runs, |run| run_state(model, run) == "right") {
        done = log({ ..model, phase: "solved", solved: model.solved + 1 }, "puzzle ${U64.to_str(model.puzzle)} solved")
        { ..done, last_msg: "${said} SOLVED puzzle ${U64.to_str(model.puzzle)} score=${U64.to_str(score(done))} grade=${grade(done)} say next" }
    } else if List.all(RocList.indices(List.len(model.white)), |i| !(bool_at(model.white, i)) or at(model.entries, i) > 0) {
        { ..model, last_msg: "${said} FULL but wrong; check names the broken runs (a broken check is a strike)" }
    } else {
        { ..model, last_msg: said }
    }
}

do_check : Model -> Model
do_check = |model| {
    states = List.map(model.runs, |run| run_state(model, run))
    right = List.len(List.keep_if(states, |s| s == "right"))
    bad = List.keep_if(model.runs, |run| run_state(model, run) == "repeat" or run_state(model, run) == "wrong_sum")
    problems = if List.is_empty(bad) { "no problems" } else { Str.join_with(List.map(bad, |run| "${run_name(model, run)} ${run_state(model, run)}"), "; ") }
    base = "CHECK ${U64.to_str(right)} of ${U64.to_str(List.len(model.runs))} runs right; ${problems}"
    if model.rules >= 2 and model.phase == "solve" and !(List.is_empty(bad)) {
        strikes = model.mistakes + 1
        if strikes >= strike_limit(model) {
            done = log({ ..model, phase: "failed", failed: model.failed + 1, mistakes: strikes }, "puzzle ${U64.to_str(model.puzzle)} failed")
            { ..done, last_msg: "${base} FAILED puzzle ${U64.to_str(model.puzzle)} strikes=${U64.to_str(strikes)}/${U64.to_str(strike_limit(model))} score=${U64.to_str(score(done))} grade=${grade(done)} say next" }
        } else {
            { ..model, mistakes: strikes, last_msg: "${base} strike ${U64.to_str(strikes)} of ${U64.to_str(strike_limit(model))}" }
        }
    } else {
        { ..model, last_msg: base }
    }
}

do_hint : Model -> Model
do_hint = |model| {
    target = List.fold(RocList.indices(List.len(model.white)), 9999, |found, i| if found == 9999 and bool_at(model.white, i) and at(model.entries, i) != at(model.digits, i) { i } else { found })
    if model.phase != "solve" {
        fail(model, over_error(model))
    } else if model.rules >= 2 and model.hints_puzzle >= hint_limit(model) {
        fail(model, "hint_limit_reached")
    } else if target == 9999 {
        fail(model, "nothing_to_hint")
    } else {
        d = at(model.digits, target)
        hinted = log({ ..model, entries: RocList.replace_at(model.entries, target, d), marks: RocList.replace_at(model.marks, target, 0), hints: model.hints + 1, hints_puzzle: model.hints_puzzle + 1 }, "hint at ${spot(model, target)}")
        settle(hinted, "HINT ${spot(model, target)} ${U64.to_str(d)} hints_left=${U64.to_str(hints_left(hinted))}")
    }
}

do_next : Model -> Model
do_next = |model| if model.phase == "solve" { fail(model, "puzzle_in_progress") } else { deal(model) }

## Empty the grid on the same puzzle; hints and strikes already spent
## stay spent, so reset cannot refund them.
do_reset : Model -> Model
do_reset = |model| {
    if model.phase != "solve" {
        fail(model, over_error(model))
    } else {
        size = model.width * model.height
        cleared = log({ ..model, entries: List.repeat(0, size), marks: List.repeat(0, size), history: [] }, "puzzle ${U64.to_str(model.puzzle)} reset")
        { ..cleared, last_msg: "RESET puzzle ${U64.to_str(model.puzzle)} hints_left=${U64.to_str(hints_left(model))} strikes=${U64.to_str(model.mistakes)}/${U64.to_str(strike_limit(model))}" }
    }
}

do_giveup : Model -> Model
do_giveup = |model| {
    if model.phase != "solve" {
        fail(model, over_error(model))
    } else {
        done = log({ ..model, phase: "failed", failed: model.failed + 1 }, "puzzle ${U64.to_str(model.puzzle)} failed")
        { ..done, last_msg: "FAILED puzzle ${U64.to_str(model.puzzle)} gave up score=${U64.to_str(score(done))} grade=${grade(done)} say next" }
    }
}

## Take back the last set, clear, mark or hint (a hint still counts).
do_undo : Model -> Model
do_undo = |model| {
    if model.phase != "solve" {
        fail(model, over_error(model))
    } else {
        match List.last(model.history) {
            Err(_) => fail(model, "nothing_to_undo")
            Ok(prev) => {
                undone = { ..model, entries: prev.entries, marks: prev.marks, history: List.take_first(model.history, List.len(model.history) - 1) }
                { ..undone, last_msg: "UNDO score=${U64.to_str(score(undone))}" }
            }
        }
    }
}

## Live arcade score: 100 a run full and right, 10 a filled cell, 50 off
## a run that repeats or sums wrong, 150 off a hint taken on this
## puzzle, 100 off a strike, and a solve bonus that climbs with the
## puzzle number (500, then 100 more a puzzle).
score : Model -> U64
score = |model| {
    states = List.map(model.runs, |run| run_state(model, run))
    right = List.len(List.keep_if(states, |s| s == "right"))
    bad = List.len(List.keep_if(states, |s| s == "repeat" or s == "wrong_sum"))
    filled = List.len(List.keep_if(model.entries, |v| v > 0))
    gain = right * 100 + filled * 10 + if model.phase == "solved" { 500 + (model.puzzle - 1) * 100 } else { 0 }
    loss = bad * 50 + model.hints_puzzle * 150 + model.mistakes * 100
    if gain > loss { gain - loss } else { 0 }
}

## Grade for this puzzle alone, so an early hint does not follow the
## player into every later puzzle.
grade : Model -> Str
grade = |model| if model.phase == "failed" { "F" } else if model.hints_puzzle == 0 and model.mistakes == 0 { "S" } else if model.hints_puzzle <= 2 and model.mistakes <= 1 { "A" } else if model.hints_puzzle <= 5 { "B" } else { "C" }

# --- Projection ----------------------------------------------------------------

## One cell, five characters wide.
cell_text : Model, U64 -> Str
cell_text = |model, i| {
    if bool_at(model.white, i) {
        v = at(model.entries, i)
        if v == 0 { "  .  " } else { "  ${U64.to_str(v)}  " }
    } else {
        across = List.keep_if(model.runs, |run| run.clue == i and run.across)
        down = List.keep_if(model.runs, |run| run.clue == i and !(run.across))
        a = List.first(across) ?? { cells: [], clue: 0, across: Bool.True, sum: 0 }
        dn = List.first(down) ?? { cells: [], clue: 0, across: Bool.False, sum: 0 }
        if List.is_empty(across) and List.is_empty(down) {
            "  #  "
        } else {
            left = if List.is_empty(down) { "  " } else { RocText.pad_left(U64.to_str(dn.sum), 2) }
            right = if List.is_empty(across) { "  " } else { "${U64.to_str(a.sum)}${spaces(2 - List.len(Str.to_utf8(U64.to_str(a.sum))))}" }
            "${left}\\${right}"
        }
    }
}

grid_lines : Model -> List(Str)
grid_lines = |model| {
    header = Str.join_with(List.map(RocList.indices(model.width), |c| "${RocText.pad_left(U64.to_str(c), 3)}  "), "|")
    rows = List.map(RocList.indices(model.height), |r| "${RocText.pad_left(U64.to_str(r), 2)} ${Str.join_with(List.map(RocList.indices(model.width), |c| cell_text(model, r * model.width + c)), "|")}")
    List.prepend(rows, "   ${header}")
}

pencil_lines : Model -> List(Str)
pencil_lines = |model| {
    marked = List.keep_if(RocList.indices(List.len(model.marks)), |i| at(model.marks, i) != 0)
    List.map(marked, |i| "pencil ${spot(model, i)}: ${marks_text(at(model.marks, i))}")
}

tally : Model -> Str
tally = |model| "solved ${U64.to_str(model.solved)}, failed ${U64.to_str(model.failed)}, hints ${U64.to_str(model.hints)}"

## The lines anyone may see: clues, entries and pencil marks.
projection : Model -> List(Str)
projection = |model| {
    state = if model.phase == "solved" { "solved; say next for another puzzle" } else if model.phase == "failed" { "failed; say next for another puzzle" } else { "${U64.to_str(List.len(List.keep_if(RocList.indices(List.len(model.white)), |i| bool_at(model.white, i) and at(model.entries, i) == 0)))} cells to fill" }
    danger = if model.rules >= 2 {
        "DANGER: a check naming broken runs is a strike (${U64.to_str(model.mistakes)}/${U64.to_str(strike_limit(model))}); ${U64.to_str(strike_limit(model))} strikes or giveup fails the puzzle. Hints left ${U64.to_str(hints_left(model))} (150 score each); undo/reset never refund hints or strikes"
    } else {
        "DANGER: legacy snapshot rules: hints are unlimited and a broken check never fails this puzzle"
    }
    List.concat(List.concat(List.concat([
        "GOAL: fill every white cell with 1-9 so each run sums to its clue with no digit repeated; solve puzzle ${U64.to_str(model.puzzle)} to advance to a harder one",
        danger,
        "puzzle ${U64.to_str(model.puzzle)}: ${state}",
        "tally: ${tally(model)} score=${U64.to_str(score(model))}",
    ], grid_lines(model)), pencil_lines(model)), ["[Hint] [Check] [Undo] [Reset] [Give Up] [Next]"])
}

status_line : Model -> Str
status_line = |model| "KAKURO viewer=${model.viewer} puzzle=${U64.to_str(model.puzzle)} phase=${model.phase} solved=${U64.to_str(model.solved)} failed=${U64.to_str(model.failed)} hints=${U64.to_str(model.hints)} hints_left=${U64.to_str(hints_left(model))} strikes=${U64.to_str(model.mistakes)}/${U64.to_str(strike_limit(model))} score=${U64.to_str(score(model))}"

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    n = List.len(model.journal)
    journal = List.map(List.drop_first(model.journal, if n > 12 { n - 12 } else { 0 }), Ui.item_text)
    root = Ui.document([
        Ui.page("Kakuro", [
            Ui.heading(1, "Kakuro as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Grid", [Ui.list("unordered", List.map(projection(model), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("kakuro", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Kakuro", root, [
        Ui.action("check", "check", "Check"),
        Ui.action("hint", "hint", "Hint"),
        Ui.action("undo", "undo", "Undo"),
        Ui.action("reset", "reset", "Reset"),
        Ui.action("giveup", "giveup", "Give Up"),
        Ui.action("next", "next", "Next puzzle"),
        Ui.action("new", "new 1", "New match"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model), model.last_msg)

# --- Records, snapshot, restore ------------------------------------------------

## Records carry clues, entries, pencil marks, the tally and the journal,
## never the puzzle's own digits.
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
id_raw_records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("kakuro") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "puzzle", value: num(model.puzzle) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "width", value: num(model.width) },
    { key: "height", value: num(model.height) },
    { key: "shape", value: RocJson.Array(List.map(RocList.indices(model.height), |r| RocJson.String(RocText.text_of(List.map(RocList.indices(model.width), |c| if bool_at(model.white, r * model.width + c) { 46 } else { 35 }))))) },
    { key: "clues", value: RocJson.Array(List.map(model.runs, |run| RocJson.String("${run_name(model, run)} ${U64.to_str(run.sum)}"))) },
    { key: "entries", value: RocJson.Array(List.map(model.entries, num)) },
    { key: "marks", value: RocJson.Array(List.map(model.marks, num)) },
    { key: "solved", value: num(model.solved) },
    { key: "failed", value: num(model.failed) },
    { key: "hints", value: num(model.hints) },
    { key: "hints_puzzle", value: num(model.hints_puzzle) },
    { key: "hints_left", value: num(hints_left(model)) },
    { key: "strikes", value: num(model.mistakes) },
    { key: "strike_limit", value: num(strike_limit(model)) },
    { key: "score", value: num(score(model)) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("kakuro") },
            { key: "result_kind", value: RocJson.String("puzzle") },
            { key: "players", value: RocJson.Array([RocJson.String("p1")]) },
            { key: "outcome", value: RocJson.String(if model.phase == "solved" { "solved" } else if model.phase == "failed" { "failed" } else { "in_progress" }) },
        ]),
    },
]), "{}")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

## A snapshot is the seed and the accepted moves; restore replays them, so
## every puzzle is the one the seed dealt. A move list that does not replay
## is refused.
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
id_raw_snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "v", value: RocJson.String("KAKURO-2") },
    { key: "rules", value: num(model.rules) },
    { key: "seed", value: num(model.seed) },
    { key: "moves", value: RocJson.from_strings(model.moves) },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]), "{}")

replay : Model, Str -> Model
replay = |model, line| if Str.starts_with(model.last_msg, "ERROR") { model } else { act(model, line) }

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) => {
        version = RocJson.get_string_or(obj, "v", "")
        rules = if version == "KAKURO-1" { 1 } else { RocJson.get_u64_or(obj, "rules", 0) }
        if (version != "KAKURO-1" and version != "KAKURO-2") or (rules != 1 and rules != 2) {
            init(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            viewer = RocJson.get_string_or(obj, "viewer", "p1")
            moves = RocJson.get_strings_or(obj, "moves", [])
            steps = RocJson.get_u64_or(obj, "steps", 0)
            if seed == 0 or seed >= 1000000007 or List.len(moves) > max_moves or !(List.any(viewers, |v| v == viewer)) {
                init(0)
            } else {
                played = List.fold(moves, { ..new_match(seed, "p1"), rules: rules }, replay)
                if Str.starts_with(played.last_msg, "ERROR") or List.len(played.moves) != List.len(moves) {
                    init(0)
                } else {
                    { ..played, viewer: viewer, steps: steps, last_msg: RocJson.get_string_or(obj, "last_msg", "") }
                }
            }
        }
    }
}

# --- Small helpers -------------------------------------------------------------

log : Model, Str -> Model
log = |model, line| { ..model, journal: Panel.journal_append(model.journal, line, max_journal) }

at : List(U64), U64 -> U64
at = |list, idx| List.get(list, idx) ?? 0

bool_at : List(Bool), U64 -> Bool
bool_at = |list, idx| List.get(list, idx) ?? Bool.False

## The bit that stands for pencil mark `d`.
bit : U64 -> U64
bit = |d| at([0, 2, 4, 8, 16, 32, 64, 128, 256, 512], d)

flat_map : List(a), (a -> List(b)) -> List(b)
flat_map = |list, f| List.fold(list, [], |acc, x| List.concat(acc, f(x)))

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

parse_digits : List(U8), U64, U64 -> { ok : Bool, value : U64 }
parse_digits = |bytes, start, count| {
    if count > 18 or start + count > List.len(bytes) {
        { ok: Bool.False, value: 0 }
    } else {
        List.fold(List.sublist(bytes, { start: start, len: count }), { ok: Bool.True, value: 0 }, |acc, b| {
            if acc.ok and b >= 48 and b <= 57 {
                { ok: Bool.True, value: acc.value * 10 + (b - 48).to_u64() }
            } else {
                { ok: Bool.False, value: 0 }
            }
        })
    }
}

# --- Tests ---------------------------------------------------------------------

run_commands : Model, List(Str) -> Model
run_commands = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

has_text : Str, Str -> Bool
has_text = |hay, needle| List.len(Str.split_on(hay, needle)) > 1

## The white cells of the puzzle in play.
whites : Model -> List(U64)
whites = |model| List.keep_if(RocList.indices(List.len(model.white)), |i| bool_at(model.white, i))

rc : Model, U64 -> Str
rc = |model, i| "${U64.to_str(i / model.width)} ${U64.to_str(i % model.width)}"

## The commands that fill every white cell with the puzzle's own digits.
solution : Model -> List(Str)
solution = |model| List.map(whites(model), |i| "set ${rc(model, i)} ${U64.to_str(at(model.digits, i))}")

## Every white cell lies in exactly one across run and one down run, and
## every run has two cells or more.
good_shape : U64 -> Bool
good_shape = |k| {
    g = shape(k)
    found = find_runs(g.width, g.height, g.white)
    cells = List.keep_if(RocList.indices(List.len(g.white)), |i| bool_at(g.white, i))
    List.len(g.white) == g.width * g.height
    and List.all(found, |r| List.len(r.cells) >= 2 and !(bool_at(g.white, r.clue)))
    and List.all(cells, |i| List.len(List.keep_if(found, |r| r.across and List.contains(r.cells, i))) == 1 and List.len(List.keep_if(found, |r| !(r.across) and List.contains(r.cells, i))) == 1)
}

## Every run of the dealt digits uses 1 to 9 once at most and adds up to
## its clue.
good_fill : Model -> Bool
good_fill = |model| List.all(model.runs, |r| {
    vals = List.map(r.cells, |i| at(model.digits, i))
    List.all(vals, |v| v >= 1 and v <= 9)
    and List.all(vals, |v| List.len(List.keep_if(vals, |x| x == v)) == 1)
    and List.fold(vals, 0.U64, |acc, v| acc + v) == r.sum
})

# Shapes: three grids, the third turned on its diagonal so it differs from the second.
expect List.all(RocList.indices(6), good_shape)
expect shape(0).width == 6 and shape(1).width == 7 and shape(2).height == 7 and shape(1).white != shape(2).white
expect List.len(find_runs(6, 6, shape(0).white)) == 14

# Deals: digits obey every run, the same seed deals the same puzzle.
expect List.all(RocList.indices(40), |s| good_fill(init(s + 1)))
expect List.all(RocList.indices(12), |s| good_fill(run_commands(init(s + 3), List.concat(solution(init(s + 3)), ["next"]))))
expect {
    m = init(42)
    m.puzzle == 1 and m.phase == "solve" and init(42).digits == m.digits and Str.starts_with(m.last_msg, "DEAL puzzle 1")
    and List.all(m.entries, |v| v == 0) and List.len(m.entries) == m.width * m.height
}

# Pencil marks toggle and a fill clears them.
expect {
    m = init(7)
    i = List.first(whites(m)) ?? 0
    a = run_commands(m, ["mark ${rc(m, i)} 123"])
    b = run_commands(a, ["mark ${rc(m, i)} 13"])
    c = run_commands(b, ["set ${rc(m, i)} 4"])
    d = run_commands(c, ["clear ${rc(m, i)}"])
    at(a.marks, i) == bit(1) + bit(2) + bit(3) and has_text(a.last_msg, "1 2 3")
    and at(b.marks, i) == bit(2) and b.last_msg == "MARK row ${U64.to_str(i / m.width)} col ${U64.to_str(i % m.width)} 2"
    and at(c.entries, i) == 4 and at(c.marks, i) == 0
    and run_commands(c, ["mark ${rc(m, i)} 5"]).last_msg == "ERROR: cell_is_filled"
    and at(d.entries, i) == 0 and Str.starts_with(d.last_msg, "CLEAR") and List.len(d.moves) == 4
}

# Refusals leave the puzzle as it was.
expect {
    m = init(7)
    i = List.first(whites(m)) ?? 0
    run_commands(m, ["set 0 0 5"]).last_msg == "ERROR: not_a_white_cell"
    and run_commands(m, ["set 99 1 5"]).last_msg == "ERROR: not_a_white_cell"
    and run_commands(m, ["set ${rc(m, i)} 10"]).last_msg == "ERROR: digit_1_to_9"
    and run_commands(m, ["set ${rc(m, i)} x"]).last_msg == "ERROR: digit_1_to_9"
    and run_commands(m, ["mark ${rc(m, i)} abc"]).last_msg == "ERROR: digits_1_to_9"
    and run_commands(m, ["mark ${rc(m, i)} 0"]).last_msg == "ERROR: digits_1_to_9"
    and run_commands(m, ["next"]).last_msg == "ERROR: puzzle_in_progress"
    and run_commands(m, ["as spectator", "set ${rc(m, i)} 5"]).last_msg == "ERROR: only_p1_solves"
    and run_commands(m, ["as bob"]).last_msg == "ERROR: invalid_viewer"
    and run_commands(m, ["new 0"]).last_msg == "ERROR: invalid_seed"
    and run_commands(m, ["frob"]).last_msg == "ERROR: unknown_command frob"
    and run_commands(m, ["set 0 0 5", "next"]).moves == []
}

# Check counts right runs and names a repeat.
expect {
    m = init(9)
    first = List.first(m.runs) ?? { cells: [], clue: 0, across: Bool.True, sum: 0 }
    a = at(first.cells, 0)
    b = at(first.cells, 1)
    twice = run_commands(m, ["set ${rc(m, a)} 3", "set ${rc(m, b)} 3", "check"])
    run_commands(m, ["check"]).last_msg == "CHECK 0 of ${U64.to_str(List.len(m.runs))} runs right; no problems"
    and first.across and has_text(twice.last_msg, "across from ${spot(m, a)} repeat")
}

# A hint fills the first cell that differs and is counted.
expect {
    m = init(11)
    i = List.first(whites(m)) ?? 0
    h = run_commands(m, ["hint"])
    at(h.entries, i) == at(m.digits, i) and h.hints == 1 and Str.starts_with(h.last_msg, "HINT")
    and List.len(h.journal) == List.len(m.journal) + 1
}

# Filling every cell solves the puzzle, and next deals another.
expect {
    m = init(13)
    s = run_commands(m, solution(m))
    nxt = run_commands(s, ["next"])
    s.phase == "solved" and s.solved == 1 and has_text(s.last_msg, "SOLVED puzzle 1")
    and run_commands(s, ["set ${rc(m, List.first(whites(m)) ?? 0)} 1"]).last_msg == "ERROR: solved_say_next"
    and run_commands(s, ["hint"]).last_msg == "ERROR: solved_say_next"
    and nxt.puzzle == 2 and nxt.phase == "solve" and nxt.solved == 1 and List.all(nxt.entries, |v| v == 0)
}

# Solving checks the clues, not the dealt digits.
expect {
    m = init(13)
    blind = { ..m, digits: List.repeat(0, List.len(m.digits)) }
    run_commands(blind, solution(m)).phase == "solved"
}

# Hints are limited per puzzle, and neither undo nor reset refunds one:
# hint-spam no longer solves a puzzle for free.
expect {
    m = init(17)
    h = run_commands(m, List.repeat("hint", 5))
    over = run_commands(h, ["hint"])
    reset = run_commands(h, ["reset"])
    h.hints_puzzle == 5 and hints_left(h) == 0 and h.phase == "solve"
    and over.last_msg == "ERROR: hint_limit_reached" and over.hints == 5
    and run_commands(h, ["undo", "hint"]).last_msg == "ERROR: hint_limit_reached"
    and List.all(reset.entries, |v| v == 0) and reset.hints_puzzle == 5
    and run_commands(reset, ["hint"]).last_msg == "ERROR: hint_limit_reached"
    and restore(snapshot(h)) == h
}

# Records and views show clues and entries, never the dealt digits.
expect {
    m = run_commands(init(19), ["hint"])
    r = records(m)
    has_text(r, "\"app_id\":\"kakuro\"") and has_text(r, "\"shape\"") and has_text(r, "\"clues\"") and !(has_text(r, "\"digits\""))
    and has_text(view(m), "Kakuro") and has_text(stdio_view(m), "KAKURO viewer=p1 puzzle=1")
    and has_text(stdio_view(m), "\\")
}

# Snapshots restore at every step and the restored puzzle finishes.
expect {
    m = init(23)
    i = List.first(whites(m)) ?? 0
    lines = ["mark ${rc(m, i)} 12", "set ${rc(m, i)} 9", "check", "hint", "set 0 0 1", "as spectator", "as p1", "clear ${rc(m, i)}", "hint"]
    walked = List.fold(lines, { model: m, ok: Bool.True }, |acc, line| {
        nxt = run_commands(acc.model, [line])
        { model: nxt, ok: acc.ok and restore(snapshot(nxt)) == nxt }
    })
    back = restore(snapshot(walked.model))
    done = run_commands(back, solution(back))
    walked.ok and back.seed == 23 and done.phase == "solved" and run_commands(done, ["next"]).puzzle == 2
}

# A bad snapshot gives a fresh match.
expect restore("junk") == init(0) and restore("junk").seed == 1
expect restore("{\"v\":\"KAKURO-1\",\"seed\":5,\"moves\":[\"set 0 0 1\"],\"viewer\":\"p1\"}") == init(0)
expect restore("{\"v\":\"KAKURO-1\",\"seed\":5,\"moves\":[],\"viewer\":\"bob\"}") == init(0)

# Commands: help, quit, new.
expect {
    m = init(3)
    has_text(run_commands(m, ["help"]).last_msg, "COMMANDS") and run_commands(m, ["quit"]).last_msg == "BYE kakuro"
    and run_commands(m, ["new 77"]).seed == 77 and Str.starts_with(run_commands(m, ["new 77"]).last_msg, "NEW match DEAL")
    and run_commands(m, ["", "help"]).steps == 1
}

spaces : U64 -> Str
spaces = |n| Str.join_with(List.repeat(" ", n), "")

# Arcade layer: live score, undo, button row; undo replays from a snapshot.
expect {
    m = init(19)
    h = run_commands(m, ["hint"])
    u = run_commands(h, ["undo"])
    score(m) == 0
    and u.entries == m.entries
    and u.hints == 1
    and run_commands(m, ["undo"]).last_msg == "ERROR: nothing_to_undo"
    and List.any(projection(m), |l| l == "[Hint] [Check] [Undo] [Reset] [Give Up] [Next]")
    and List.any(projection(m), |l| Str.starts_with(l, "GOAL:"))
    and List.any(projection(m), |l| Str.starts_with(l, "DANGER:"))
    and restore(snapshot(u)) == u
}

# Win to completion: a clean solve grades S, banks the escalating bonus,
# and next deals a harder puzzle with fewer hints.
expect {
    m = init(29)
    s = run_commands(m, solution(m))
    nxt = run_commands(s, ["Next puzzle"])
    s.phase == "solved" and s.solved == 1 and has_text(s.last_msg, "grade=S")
    and score(s) > 500 and nxt.puzzle == 2 and nxt.phase == "solve"
    and hint_limit(nxt) == 4 and hints_left(nxt) == 4 and nxt.mistakes == 0
    and restore(snapshot(s)) == s and restore(snapshot(nxt)) == nxt
}

# Lose to completion: three broken checks strike the puzzle out, play
# stops, and next deals a fresh one with the failure on the tally.
expect {
    m = init(31)
    first = List.first(m.runs) ?? { cells: [], clue: 0, across: Bool.True, sum: 0 }
    a = at(first.cells, 0)
    b = at(first.cells, 1)
    bad = ["set ${rc(m, a)} 3", "set ${rc(m, b)} 3"]
    one = run_commands(m, List.concat(bad, ["check"]))
    lost = run_commands(one, ["check", "check"])
    nxt = run_commands(lost, ["[Next]"])
    has_text(one.last_msg, "strike 1 of 3") and one.mistakes == 1 and one.phase == "solve"
    and lost.phase == "failed" and lost.failed == 1 and has_text(lost.last_msg, "FAILED puzzle 1")
    and has_text(lost.last_msg, "grade=F")
    and run_commands(lost, ["set ${rc(m, a)} 1"]).last_msg == "ERROR: failed_say_next"
    and run_commands(lost, ["undo"]).last_msg == "ERROR: failed_say_next"
    and nxt.puzzle == 2 and nxt.phase == "solve" and nxt.failed == 1 and nxt.mistakes == 0
    and restore(snapshot(lost)) == lost
}

# Every declared button label works typed verbatim, brackets and all,
# as do the multi-word labels; giveup loses and next recovers.
expect {
    m = init(37)
    h = run_commands(m, ["[Hint]"])
    c = run_commands(h, ["[Check]"])
    u = run_commands(c, ["[Undo]"])
    r = run_commands(u, ["[Reset]"])
    g = run_commands(r, ["[Give Up]"])
    nxt = run_commands(g, ["[Next]"])
    h.hints == 1 and Str.starts_with(c.last_msg, "CHECK") and u.entries == m.entries
    and Str.starts_with(r.last_msg, "RESET") and g.phase == "failed" and g.failed == 1
    and nxt.puzzle == 2 and nxt.phase == "solve"
    and run_commands(m, ["Give Up"]).phase == "failed"
    and run_commands(m, ["resign"]).phase == "failed"
    and run_commands(m, ["New match"]).seed == 1
    and restore(snapshot(g)) == g
}

# Case-insensitive viewers and aliases; a spectator cannot reset the
# match out from under the solver.
expect {
    m = init(41)
    i = List.first(whites(m)) ?? 0
    spec = run_commands(m, ["as Spectator"])
    run_commands(m, ["as P1"]).viewer == "p1" and spec.viewer == "spectator"
    and run_commands(spec, ["new 5"]).last_msg == "ERROR: only_p1_solves"
    and run_commands(spec, ["New match"]).last_msg == "ERROR: only_p1_solves"
    and at(run_commands(m, ["place ${rc(m, i)} 4"]).entries, i) == 4
    and at(run_commands(m, ["place ${rc(m, i)} 4", "erase ${rc(m, i)}"]).entries, i) == 0
    and at(run_commands(m, ["pencil ${rc(m, i)} 12"]).marks, i) == bit(1) + bit(2)
    and run_commands(m, ["restart"]).last_msg == run_commands(m, ["reset"]).last_msg
}

# Nothing is silently swallowed: extra arguments, redundant fills and
# duplicate pencil digits are all refused and record no move.
expect {
    m = init(43)
    i = List.first(whites(m)) ?? 0
    filled = run_commands(m, ["set ${rc(m, i)} 4"])
    run_commands(m, ["set ${rc(m, i)} 4 extra"]).last_msg == "ERROR: usage_set_row_col_digit"
    and run_commands(m, ["hint please"]).last_msg == "ERROR: usage_hint_takes_no_args"
    and run_commands(m, ["check now"]).last_msg == "ERROR: usage_check_takes_no_args"
    and run_commands(m, ["new 5 6"]).last_msg == "ERROR: usage_new_seed"
    and run_commands(m, ["as p1 extra"]).last_msg == "ERROR: usage_as_p1_or_spectator"
    and run_commands(filled, ["set ${rc(m, i)} 4"]).last_msg == "ERROR: already_set"
    and run_commands(m, ["clear ${rc(m, i)}"]).last_msg == "ERROR: cell_already_empty"
    and run_commands(m, ["set ${rc(m, i)} 0"]).last_msg == "ERROR: digit_1_to_9"
    and run_commands(m, ["mark ${rc(m, i)} 11"]).last_msg == "ERROR: duplicate_mark_digit"
    and run_commands(m, ["set 999999999999 1 5"]).last_msg == "ERROR: not_a_white_cell"
    and run_commands(m, ["hint please", "set ${rc(m, i)} 4 extra"]).moves == []
}

# A seed that is a multiple of the modulus still deals a match whose
# snapshot restores, instead of seed 0, which restore refuses.
expect {
    fresh = run_commands(init(3), ["new 1000000007"])
    fresh.seed == 1 and restore(snapshot(fresh)) == fresh
    and init(1000000007).seed == 1
}

# Legacy KAKURO-1 snapshots replay under the original rules: unlimited
# hints still finish the puzzle and broken checks never fail it. The
# restored match then round-trips through a KAKURO-2 snapshot.
expect {
    m = init(17)
    hint_moves = Str.join_with(List.repeat("\"hint\"", List.len(whites(m))), ",")
    legacy = restore("{\"v\":\"KAKURO-1\",\"seed\":17,\"moves\":[${hint_moves}],\"viewer\":\"p1\"}")
    first = List.first(m.runs) ?? { cells: [], clue: 0, across: Bool.True, sum: 0 }
    a = at(first.cells, 0)
    b = at(first.cells, 1)
    checked = restore("{\"v\":\"KAKURO-1\",\"seed\":17,\"moves\":[\"set ${rc(m, a)} 3\",\"set ${rc(m, b)} 3\",\"check\",\"check\",\"check\"],\"viewer\":\"p1\"}")
    legacy.rules == 1 and legacy.phase == "solved" and legacy.hints == List.len(whites(m))
    and checked.phase == "solve" and checked.mistakes == 0
    and restore(snapshot(legacy)) == legacy
    and has_text(snapshot(legacy), "KAKURO-2")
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
