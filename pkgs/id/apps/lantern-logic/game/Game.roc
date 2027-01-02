# Lantern Logic: find the hidden lantern switches.
#
# Some squares of the grid hide a lantern switch. The number beside each row
# and under each column says how many switches it holds, no two switches
# touch (not even corner to corner), and a few squares are windows: a window
# never holds a switch and shows how many of its eight neighbours do. Light a
# lantern on every switch and nowhere else to solve the puzzle.
#
# The Tutorial is one fixed 5 by 5 puzzle with exactly one solution. Normal
# (6 by 6, six switches) and Hard (7 by 7, seven switches) are dealt from the
# seed: the switches are placed first, then windows are opened one at a time
# until a solver finds exactly one solution. A row, a column or a window that
# has too many lanterns is marked with ! as soon as it does.
#
# Board squares are 0 for blank, 1 for a lantern and 2 for a dot, a note that
# the square is dark. Windows are 0 for none, else one more than the count.
import lib.RocNum
import kit.Tape
import rng.Rng
import lib.RocList
import primitives.Cohort

Model : {
    seed : U64, difficulty : U64, side : U64, truth : List(U64), windows : List(U64),
    row_clues : List(U64), col_clues : List(U64), board : List(U64),
    cx : U64, cy : U64, marks : U64, phase : Str, path : Str,
    msg : Str, hints_total : U64, presses_total : U64, undos_total : U64,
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
}

max_path : U64
max_path = 900

seed_count : U64
seed_count = 90

total : List(U64) -> U64
total = |xs| List.fold(xs, 0, |a, v| a + v)

## ---- puzzles -----------------------------------------------------------------

Puzzle : { side : U64, row_clues : List(U64), col_clues : List(U64), windows : List(U64) }

side_of : U64 -> U64
side_of = |difficulty| if difficulty == 1 { 5 } else if difficulty == 2 { 6 } else { 7 }

## The squares around square i, corners included.
around : U64, U64 -> List(U64)
around = |n, i| List.keep_if(RocList.indices(n * n), |j| j != i and RocNum.abs_diff(j / n, i / n) <= 1 and RocNum.abs_diff(j % n, i % n) <= 1)

## How many of the squares around i are set in a 0/1 grid.
lit_around : U64, List(U64), U64 -> U64
lit_around = |n, grid, i| List.fold(around(n, i), 0, |a, j| a + (List.get(grid, j) ?? 0))

Clues : { rows : List(U64), cols : List(U64) }

clues_of : U64, List(U64) -> Clues
clues_of = |n, grid| {
    rows = List.map(RocList.indices(n), |r| total(List.sublist(grid, { start: r * n, len: n })))
    cols = List.map(RocList.indices(n), |c| List.fold(RocList.indices(n), 0, |a, r| a + (List.get(grid, r * n + c) ?? 0)))
    { rows, cols }
}

## Every row pattern with no two switches side by side.
patterns : U64 -> List(List(U64))
patterns = |n| List.fold(RocList.indices(n), [[]], |acc, _k| List.fold(acc, [], |out, p| {
    with_off = List.append(out, List.append(p, 0))
    if (List.last(p) ?? 0) == 0 { List.append(with_off, List.append(p, 1)) } else { with_off }
}))

## A row that touches no switch of the row above it, straight or diagonal.
clear_of : List(U64), List(U64), U64 -> Bool
clear_of = |above, p, n| !List.any(RocList.indices(n), |c| {
    is_on = List.get(p, c) ?? 0
    left = if c > 0 { List.get(above, c - 1) ?? 0 } else { 0 }
    right = List.get(above, c + 1) ?? 0
    is_on == 1 and (left == 1 or right == 1 or (List.get(above, c) ?? 0) == 1)
})

## Every window in row r agrees with the grid, whose rows reach past r.
windows_hold : Puzzle, List(U64), U64 -> Bool
windows_hold = |pz, grid, r| {
    n = pz.side
    !List.any(RocList.indices(n), |c| {
        w = List.get(pz.windows, r * n + c) ?? 0
        w != 0 and lit_around(n, grid, r * n + c) + 1 != w
    })
}

fits : Puzzle, List(U64), List(U64), U64, List(U64) -> Bool
fits = |pz, grid, colsum, r, p| {
    n = pz.side
    count_ok = total(p) == (List.get(pz.row_clues, r) ?? 0)
    dark_windows = !List.any(RocList.indices(n), |c| (List.get(p, c) ?? 0) == 1 and (List.get(pz.windows, r * n + c) ?? 0) != 0)
    above = if r > 0 { List.sublist(grid, { start: (r - 1) * n, len: n }) } else { [] }
    cols_ok = !List.any(RocList.indices(n), |c| (List.get(colsum, c) ?? 0) + (List.get(p, c) ?? 0) > (List.get(pz.col_clues, c) ?? 0))
    if !count_ok or !dark_windows or !cols_ok or !clear_of(above, p, n) {
        Bool.False
    } else if r > 0 {
        windows_hold(pz, List.concat(grid, p), r - 1)
    } else { Bool.True }
}

## Counts solutions row by row, stopping at two.
count_rows : Puzzle, List(List(U64)), List(U64), List(U64), U64 -> U64
count_rows = |pz, rows_of, grid, colsum, found| {
    n = pz.side
    r = List.len(grid) / n
    if found >= 2 {
        found
    } else if r == n {
        if colsum == pz.col_clues and windows_hold(pz, grid, n - 1) { found + 1 } else { found }
    } else {
        List.fold(rows_of, found, |f, p|
            if f >= 2 or !fits(pz, grid, colsum, r, p) { f }
            else { count_rows(pz, rows_of, List.concat(grid, p), List.map_with_index(colsum, |s, c| s + (List.get(p, c) ?? 0)), f) })
    }
}

## How many solutions the puzzle has, counting no further than two.
solutions : Puzzle -> U64
solutions = |pz| count_rows(pz, patterns(pz.side), [], List.repeat(0, pz.side), 0)

Placed : { rng : U64, grid : List(U64) }

## Places up to `left` switches at random free squares, 400 draws at most.
place : U64, Placed, U64, U64 -> Placed
place = |n, acc, left, tries|
    if left == 0 or tries == 0 {
        acc
    } else {
        d = Rng.park_miller_sample(acc.rng, n * n)
        crowded = (List.get(acc.grid, d.index) ?? 0) == 1 or lit_around(n, acc.grid, d.index) > 0
        if crowded {
            place(n, { rng: d.rng, grid: acc.grid }, left, tries - 1)
        } else {
            place(n, { rng: d.rng, grid: List.set(acc.grid, d.index, 1) ?? acc.grid }, left - 1, tries - 1)
        }
    }

## Opens windows on random dark squares until the solution is unique.
open_windows : Puzzle, List(U64), U64 -> Puzzle
open_windows = |pz, truth, rng|
    if solutions(pz) == 1 {
        pz
    } else {
        n = pz.side
        d = Rng.park_miller_sample(rng, n * n)
        taken = (List.get(truth, d.index) ?? 0) == 1 or (List.get(pz.windows, d.index) ?? 0) != 0
        if taken {
            open_windows(pz, truth, d.rng)
        } else {
            shown = List.set(pz.windows, d.index, lit_around(n, truth, d.index) + 1) ?? pz.windows
            open_windows({ ..pz, windows: shown }, truth, d.rng)
        }
    }

## The fixed tutorial: four switches and two windows.
tutorial_truth : List(U64)
tutorial_truth = List.map(RocList.indices(25), |i| if i == 1 or i == 8 or i == 15 or i == 22 { 1 } else { 0 })

Dealt : { truth : List(U64), puzzle : Puzzle }

deal : U64, U64 -> Dealt
deal = |seed, difficulty| {
    n = side_of(difficulty)
    if difficulty == 1 {
        truth = tutorial_truth
        clues = clues_of(n, truth)
        windows = List.map(RocList.indices(n * n), |i| if i == 6 or i == 12 { lit_around(n, truth, i) + 1 } else { 0 })
        { truth, puzzle: { side: n, row_clues: clues.rows, col_clues: clues.cols, windows } }
    } else {
        placed = place(n, { rng: seed + 1, grid: List.repeat(0, n * n) }, n, 400)
        clues = clues_of(n, placed.grid)
        bare = { side: n, row_clues: clues.rows, col_clues: clues.cols, windows: List.repeat(0, n * n) }
        { truth: placed.grid, puzzle: open_windows(bare, placed.grid, placed.rng) }
    }
}

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    dealt = deal(s, difficulty)
    pz = dealt.puzzle
    {
        seed: s, difficulty, side: pz.side, truth: dealt.truth, windows: pz.windows,
        row_clues: pz.row_clues, col_clues: pz.col_clues, board: List.repeat(0, pz.side * pz.side),
        cx: 0, cy: 0, marks: 0, phase: "in_progress", path: "",
        msg: "", hints_total: 0, presses_total: 0, undos_total: 0,
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

puzzle_of : Model -> Puzzle
puzzle_of = |m| { side: m.side, row_clues: m.row_clues, col_clues: m.col_clues, windows: m.windows }

## ---- rules -----------------------------------------------------------------------

level_name : Model -> Str
level_name = |m| if m.difficulty == 1 { "Tutorial" } else if m.difficulty == 2 { "Normal" } else { "Hard" }

lamps : Model -> List(U64)
lamps = |m| List.map(m.board, |v| if v == 1 { 1 } else { 0 })

row_over : Model -> List(Bool)
row_over = |m| {
    clues = clues_of(m.side, lamps(m))
    List.map_with_index(clues.rows, |k, r| k > (List.get(m.row_clues, r) ?? 0))
}

col_over : Model -> List(Bool)
col_over = |m| {
    clues = clues_of(m.side, lamps(m))
    List.map_with_index(clues.cols, |k, c| k > (List.get(m.col_clues, c) ?? 0))
}

touching : Model -> Bool
touching = |m| {
    lit = lamps(m)
    List.any(RocList.indices(m.side * m.side), |i| (List.get(lit, i) ?? 0) == 1 and lit_around(m.side, lit, i) > 0)
}

## A window with more lanterns around it than it shows.
window_over : Model, U64 -> Bool
window_over = |m, i| {
    w = List.get(m.windows, i) ?? 0
    w != 0 and lit_around(m.side, lamps(m), i) + 1 > w
}

any_over : Model -> Bool
any_over = |m| List.any(row_over(m), |b| b) or List.any(col_over(m), |b| b) or List.any(RocList.indices(m.side * m.side), |i| window_over(m, i))

switches : Model -> U64
switches = |m| total(m.truth)

window_count : Model -> U64
window_count = |m| List.count_if(m.windows, |w| w != 0)

## Lantern presses allowed per attempt; spending them all without a
## solve loses the puzzle. Hints and undos are capped per puzzle too,
## and their counts survive undo and reset, so neither is a free oracle.
press_budget : Model -> U64
press_budget = |m| 3 * switches(m)

hint_cap : U64
hint_cap = 3

undo_cap : U64
undo_cap = 10

## Carry the hint/press/undo debt onto a fresh board of the same seed.
with_meta : Model, Model -> Model
with_meta = |m, fresh| { ..fresh, hints_total: m.hints_total, presses_total: m.presses_total, undos_total: m.undos_total }

## ---- play ----------------------------------------------------------------------

step : Model, Str -> Model
step = |m, key| {
    n = m.side
    room = if key == "w" { m.cy > 0 } else if key == "s" { m.cy < n - 1 } else if key == "a" { m.cx > 0 } else { m.cx < n - 1 }
    if !room {
        m
    } else {
        cx = if key == "a" { m.cx - 1 } else if key == "d" { m.cx + 1 } else { m.cx }
        cy = if key == "w" { m.cy - 1 } else if key == "s" { m.cy + 1 } else { m.cy }
        { ..m, cx, cy, path: "${m.path}${key}", msg: "" }
    }
}

## X lights or clears a lantern; Z puts or clears a dot. Windows stay as they are.
mark : Model, Str -> Model
mark = |m, key| {
    i = m.cy * m.side + m.cx
    if (List.get(m.windows, i) ?? 0) != 0 {
        m
    } else {
        now = List.get(m.board, i) ?? 0
        next_value = if key == "x" { if now == 1 { 0 } else { 1 } } else if now == 2 { 0 } else { 2 }
        board = List.set(m.board, i, next_value) ?? m.board
        counted = if key == "x" { m.marks + 1 } else { m.marks }
        pressed = if key == "x" { m.presses_total + 1 } else { m.presses_total }
        marked = { ..m, board, marks: counted, presses_total: pressed, path: "${m.path}${key}", msg: "" }
        if lamps(marked) == m.truth { { ..marked, phase: "won" } }
        else if counted >= press_budget(m) { { ..marked, phase: "lost" } }
        else { marked }
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)

## Buttons, arrows, words and capitals canonicalise to the tape keys.
## Case, surrounding [brackets] and a leading / are ignored, so the
## button deck, the text box and the terminal drive the same commands.
lower_ascii : Str -> Str
lower_ascii = |text| match Str.from_utf8(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) {
    Ok(lowered) => lowered
    Err(_) => ""
}

unbracket : Str -> Str
unbracket = |word|
    if Str.starts_with(word, "[") and Str.ends_with(word, "]") and Str.count_utf8_bytes(word) > 2 {
        Str.drop_suffix(Str.drop_prefix(word, "["), "]")
    } else if Str.starts_with(word, "/") and Str.count_utf8_bytes(word) > 1 {
        Str.drop_prefix(word, "/")
    } else { word }

normalize : Str -> Str
normalize = |raw| unbracket(lower_ascii(Str.trim(raw)))

canon : Str -> Str
canon = |key|
    if key == "^" or key == "up" or key == "north" or key == "w" { "w" }
    else if key == "down" or key == "south" or key == "s" { "s" }
    else if key == "<" or key == "left" or key == "west" or key == "a" { "a" }
    else if key == ">" or key == "right" or key == "east" or key == "d" { "d" }
    else if key == "lantern" or key == "light" or key == "toggle" or key == "enter" or key == "space" or key == "x" { "x" }
    else if key == "dot" or key == "mark" or key == "z" { "z" }
    else if key == "hint" or key == "clue" or key == "h" { "h" }
    else if key == "undo" or key == "back" or key == "u" { "u" }
    else if key == "level" or key == "difficulty" or key == "v" { "v" }
    else if key == "reset" or key == "restart" or key == "retry" or key == "r" { "reset" }
    else if key == "next" or key == "continue" or key == "n" { "next" }
    else if key == "help" or key == "commands" or key == "?" { "help" }
    else { key }

## Hint: jump the cursor to the first switch still dark (or, when all
## are lit, to a lantern that should not be there). Recorded on the
## tape as `h`, so restore replays it; each hint costs 100 points.
hint : Model -> Model
hint = |m| {
    cells = RocList.indices(m.side * m.side)
    dark = List.keep_if(cells, |i| (List.get(m.truth, i) ?? 0) == 1 and (List.get(m.board, i) ?? 0) != 1)
    wrong = List.keep_if(cells, |i| (List.get(m.truth, i) ?? 0) == 0 and (List.get(m.board, i) ?? 0) == 1)
    target = List.first(dark) ?? (List.first(wrong) ?? (m.cy * m.side + m.cx))
    note = if List.is_empty(dark) { "Hint: that lantern stands on no switch. Clear it." } else { "Hint: the cursor is on a switch still dark." }
    { ..m, cx: target % m.side, cy: target / m.side, path: "${m.path}h", hints_total: m.hints_total + 1, msg: note }
}

## Hints ever taken on this seed, undone and reset ones included.
hints_used : Model -> U64
hints_used = |m| m.hints_total

hints_on_tape : Model -> U64
hints_on_tape = |m| List.count_if(Str.to_utf8(m.path), |b| b == 104)

## Undo replays the tape minus its last input, so snapshots stay exact.
undo : Model -> Model
undo = |m|
    if m.path == "" { m }
    else {
        kept = Str.join_with(List.drop_last(Str.split_on(m.path, ""), 1), "")
        replayed = play(start(m.seed, m.difficulty), kept)
        { ..with_meta(m, replayed), undos_total: m.undos_total + 1, msg: "" }
    }

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    text = if raw == " " { "space" } else { normalize(raw) }
    key = canon(text)
    refuse = |note| { ..m, msg: "NOTICE: ${note}" }
    if Str.contains(text, " ") {
        refuse("one command at a time; '${Str.trim(raw)}' has extra words and nothing changed.")
    } else if key == "help" {
        { ..m, msg: "Move with w/a/s/d or the arrow buttons, lantern (x) lights or clears, dot (z) notes a dark square, level (v) before play, hint (h, ${hint_cap.to_str()} max, 100 pts each), undo (u, ${undo_cap.to_str()} max), reset retries this seed, next after a solve or a loss. Solve within ${press_budget(m).to_str()} lantern presses." }
    } else if key == "reset" {
        with_meta(m, start(m.seed, m.difficulty))
    } else if key == "next" {
        if m.phase == "won" {
            start(m.seed + 1, if m.difficulty < 3 { m.difficulty + 1 } else { 3 })
        } else if m.phase == "lost" {
            start(m.seed + 1, if m.difficulty > 1 { m.difficulty - 1 } else { 1 })
        } else {
            refuse("next unlocks once this puzzle is solved or lost.")
        }
    } else if key == "u" {
        if m.phase == "lost" { refuse("this puzzle is lost; reset to retry it or next for an easier one.") }
        else if m.path == "" { refuse("nothing to undo yet.") }
        else if m.undos_total >= undo_cap { refuse("no undos left on this puzzle (${undo_cap.to_str()} max).") }
        else { undo(m) }
    } else if m.phase != "in_progress" {
        refuse("this puzzle is ${m.phase}; reset to retry it or next to move on.")
    } else if key == "v" {
        if m.path == "" { with_meta(m, start(m.seed, 1 + m.difficulty % 3)) }
        else { refuse("the level is locked once play starts; reset first to change it.") }
    } else if key == "w" or key == "a" or key == "s" or key == "d" {
        moved = step(m, key)
        if moved.path == m.path { refuse("the cursor is already at that edge of the grid.") } else { capped(moved) }
    } else if key == "x" or key == "z" {
        if (List.get(m.windows, m.cy * m.side + m.cx) ?? 0) != 0 {
            refuse("a window never holds a lantern or a dot; it counts the switches around it.")
        } else { capped(mark(m, key)) }
    } else if key == "h" {
        if m.hints_total >= hint_cap { refuse("no hints left on this puzzle (${hint_cap.to_str()} max, and undo or reset does not refund them).") }
        else { capped(hint(m)) }
    } else {
        refuse("unknown command '${Str.trim(raw)}'. Try lantern, dot, hint, undo, level, reset, next or help.")
    }
}

wants : Model -> Str
wants = |_m| "{}"

## 500 for a solve, plus 25 for every lantern press under twice the switch count.
points : Model -> U64
points = |m| {
    par = 2 * switches(m)
    base = if m.presses_total >= par { 500 } else { 500 + 25 * (par - m.presses_total) }
    penalty = 100 * hints_used(m)
    if m.phase != "won" { 0 } else if base > penalty + 100 { base - penalty } else { 100 }
}

## Live score while playing: 50 per lantern standing, so the number
## moves before the solve lands.
live_score : Model -> U64
live_score = |m|
    if m.phase == "won" { points(m) }
    else if m.phase == "lost" { 0 }
    else { 50 * (if total(lamps(m)) > switches(m) { switches(m) } else { total(lamps(m)) }) }

grade : Model -> Str
grade = |m|
    if m.phase == "lost" { "F" }
    else if hints_used(m) == 0 and m.presses_total <= switches(m) { "S" }
    else if hints_used(m) <= 1 and m.presses_total <= 2 * switches(m) { "A" }
    else if hints_used(m) <= 3 { "B" }
    else { "C" }

## ---- view ----------------------------------------------------------------------

cell_text : Model, U64, U64 -> Str
cell_text = |m, r, c| {
    i = r * m.side + c
    w = List.get(m.windows, i) ?? 0
    v = List.get(m.board, i) ?? 0
    glyph = if w != 0 { (w - 1).to_str() } else if v == 1 { "L" } else if v == 2 { "-" } else { "." }
    if c == m.cx and r == m.cy { "[${glyph}]" }
    else if w != 0 and window_over(m, i) { "(${glyph}!" }
    else if w != 0 { "(${glyph})" }
    else { " ${glyph} " }
}

grid_text : Model -> Str
grid_text = |m| {
    n = m.side
    rows = row_over(m)
    cols = col_over(m)
    lines = List.map(RocList.indices(n), |r| {
        cells = Str.join_with(List.map(RocList.indices(n), |c| cell_text(m, r, c)), "")
        clue = (List.get(m.row_clues, r) ?? 0).to_str()
        if (List.get(rows, r) ?? Bool.False) { "${cells}  ${clue} !" } else { "${cells}  ${clue}" }
    })
    clue_line = Str.join_with(List.map(m.col_clues, |k| " ${k.to_str()} "), "")
    flags = Str.join_with(List.map(cols, |b| if b { " ! " } else { "   " }), "")
    Str.join_with(List.concat(lines, [clue_line, flags]), "\n")
}

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m| {
    i = m.cy * m.side + m.cx
    if m.msg != "" { m.msg }
    else if m.phase == "won" { "Solved! Every lantern is lit." }
    else if m.phase == "lost" { "Out of lantern presses. Reset to retry this seed, or next for an easier puzzle." }
    else if touching(m) { "Two lanterns touch. Switches never do." }
    else if any_over(m) { "Too many lanterns where ! shows." }
    else if m.path == "" { "Light a lantern on every hidden switch. Numbers count switches per row and column." }
    else if (List.get(m.windows, i) ?? 0) != 0 { "A window: no switch, and it counts the switches around it." }
    else { "Switches never touch, not even at corners." }
}

## The declared button row: only commands that work right now, each
## label working exactly as shown when typed, bracketed or not.
buttons_line : Model -> Str
buttons_line = |m|
    if m.phase == "won" {
        if m.undos_total < undo_cap { "Buttons: [next] [undo] [reset] [help]" } else { "Buttons: [next] [reset] [help]" }
    } else if m.phase == "lost" {
        "Buttons: [reset] [next] [help]"
    } else {
        hint_button = if m.hints_total < hint_cap { " [hint]" } else { "" }
        undo_button = if m.path != "" and m.undos_total < undo_cap { " [undo]" } else { "" }
        level_button = if m.path == "" { " [level]" } else { "" }
        reset_button = if m.path != "" { " [reset]" } else { "" }
        "Buttons: [^] [<] [down] [>] [lantern] [dot]${level_button}${hint_button}${undo_button}${reset_button} [help]"
    }

view : Model -> Str
view = |m| {
    lit = total(lamps(m))
    remaining = if press_budget(m) > m.marks { press_budget(m) - m.marks } else { 0 }
    grade_line = if m.phase == "won" or m.phase == "lost" { "  Grade ${grade(m)}" } else { "" }
    danger_line = if m.phase == "lost" { "\nDANGER: puzzle lost - out of lantern presses." }
        else if m.phase == "in_progress" and remaining <= 3 { "\nDANGER: only ${remaining.to_str()} lantern presses left before this puzzle is lost." }
        else { "" }
    "LANTERN LOGIC  ${level_name(m)}  Score ${live_score(m).to_str()} pts${grade_line}\nGOAL: light a lantern on every hidden switch and nowhere else, within ${press_budget(m).to_str()} lantern presses.${danger_line}\n${grid_text(m)}\nLanterns ${lit.to_str()} of ${switches(m).to_str()}  Presses ${m.marks.to_str()}/${press_budget(m).to_str()}  Hints ${hints_used(m).to_str()}/${hint_cap.to_str()}  Undos ${m.undos_total.to_str()}/${undo_cap.to_str()}\n${notice(m)}\n${buttons_line(m)}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else { "hard" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    ar_lvl = level_name(m)
    ar_pts = live_score(m).to_str()
    ar_elig_json = if m.hints_total == 0 and m.undos_total == 0 { "true" } else { "false" }
    ar_summary = "Lantern Logic ${m.phase} on ${ar_lvl}, ${ar_pts} points"
    ar_result = "{\"app_id\":\"lantern-logic\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${ar_pts},\"outcome\":\"${m.phase}\",\"leaderboard_eligible\":${ar_elig_json},\"level\":\"${ar_lvl}\",\"difficulty\":${m.difficulty.to_str()},\"moves\":${m.marks.to_str()},\"hints\":${m.hints_total.to_str()},\"undos\":${m.undos_total.to_str()},\"summary\":\"${ar_summary}\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${ar_pts},\"p1\":${ar_pts},\"marks\":${m.marks.to_str()},\"switches\":${switches(m).to_str()},\"windows\":${window_count(m).to_str()},\"app_result\":${ar_result}}"
}

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# The header holds the seed and the level; the tape holds every accepted
# input, so restore deals the same puzzle and replays every mark. A plain
# run saves exactly as it always has. Only when hint/press/undo debt
# outruns what the tape itself shows (an undone hint, a reset after
# pressing) is an additive ";hints,presses,undos" suffix appended, and
# restore clamps it to reachable counts and demands an exact re-save.
snapshot : Model -> Str
snapshot = |m| {
    base = Tape.write("LL1", m.seed, m.difficulty, m.path)
    if m.hints_total == hints_on_tape(m) and m.presses_total == m.marks and m.undos_total == 0 {
        base
    } else {
        "${base};${m.hints_total.to_str()},${m.presses_total.to_str()},${m.undos_total.to_str()}"
    }
}

bad_save : Model
bad_save = { ..init(0), msg: "NOTICE: that save was not recognised; started a fresh Normal puzzle." }

clamp : U64, U64, U64 -> U64
clamp = |value, low, high| if value < low { low } else if value > high { high } else { value }

restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, ";")
    if List.len(parts) == 1 {
        Tape.replay(text, "LL1", { seeds: seed_count, levels: 3, budget: max_path }, start, |m, key| update(m, 1, key), snapshot) ?? bad_save
    } else if List.len(parts) == 2 {
        base_text = List.get(parts, 0) ?? ""
        fields = Str.split_on(List.get(parts, 1) ?? "", ",")
        rebuilt = Tape.replay(base_text, "LL1", { seeds: seed_count, levels: 3, budget: max_path }, start, |m, key| update(m, 1, key), snapshot)
        match rebuilt {
            Ok(m) => {
                hints = clamp(U64.from_str(List.get(fields, 0) ?? "") ?? 999, hints_on_tape(m), hint_cap)
                presses = clamp(U64.from_str(List.get(fields, 1) ?? "") ?? 999999, m.marks, 100000)
                undos = clamp(U64.from_str(List.get(fields, 2) ?? "") ?? 999, 0, undo_cap)
                restored = { ..m, hints_total: hints, presses_total: presses, undos_total: undos }
                if List.len(fields) == 3 and snapshot(restored) == text { restored } else { bad_save }
            }
            Err(_) => bad_save
        }
    } else { bad_save }
}

## ---- tests -------------------------------------------------------------------

lit_cells : List(U64) -> List(U64)
lit_cells = |grid| List.keep_if(RocList.indices(List.len(grid)), |i| (List.get(grid, i) ?? 0) == 1)

set_cells : List(U64) -> List(U64)
set_cells = |cells| List.keep_if(RocList.indices(List.len(cells)), |i| (List.get(cells, i) ?? 0) != 0)

## Seed 0 on Normal, one lantern per switch.
route_zero : Str
route_zero = "ddxdddxssaaaaaxsddddxssaaaaxddx"

## The tutorial, reached with V twice before play.
route_tutorial : Str
route_tutorial = "vvdxsddxssaaaxsddx"

# The tutorial has exactly one solution, and dropping either window breaks that.
expect {
    tut = puzzle_of(start(0, 1))
    solutions(tut) == 1 and solutions({ ..tut, windows: List.set(tut.windows, 6, 0) ?? [] }) == 2 and solutions({ ..tut, windows: List.set(tut.windows, 12, 0) ?? [] }) == 2
}
expect {
    tut = start(0, 1)
    tut.row_clues == [1, 1, 0, 1, 1] and tut.col_clues == [1, 1, 1, 1, 0] and set_cells(tut.windows) == [6, 12] and List.get(tut.windows, 6) == Ok(2) and List.get(tut.windows, 12) == Ok(2)
}
expect deal(0, 1) == deal(37, 1)
expect List.len(patterns(5)) == 13 and List.len(patterns(6)) == 21 and List.len(patterns(7)) == 34
expect around(5, 0) == [1, 5, 6] and List.len(around(5, 12)) == 8 and List.len(around(6, 11)) == 5
expect {
    m = init(0)
    lit_cells(m.truth) == [2, 5, 12, 22, 30, 32] and set_cells(m.windows) == [3, 4, 7, 10, 13, 23, 26, 28] and m.row_clues == [2, 0, 1, 1, 0, 2] and m.col_clues == [2, 0, 2, 0, 1, 1]
}
expect List.get(init(0).windows, 7) == Ok(3) and List.get(init(0).windows, 3) == Ok(2)
expect {
    m = start(0, 3)
    lit_cells(m.truth) == [3, 5, 7, 17, 20, 32, 41] and window_count(m) == 11 and total(m.windows) == 17
}
expect {
    m = init(5)
    lit_cells(m.truth) == [5, 6, 14, 18, 27, 35] and set_cells(m.windows) == [0, 8, 9, 10, 12, 16, 21, 24, 25, 30, 34]
}
expect lit_cells(init(1).truth) == [6, 9, 11, 25, 28] and lit_cells(start(1, 3).truth) == [11, 13, 22, 34, 35, 37, 46]
expect solutions(puzzle_of(init(0))) == 1 and solutions(puzzle_of(init(7))) == 1 and solutions(puzzle_of(start(4, 3))) == 1 and solutions(puzzle_of(start(10, 3))) == 1
expect window_count(init(7)) == 0 and window_count(start(10, 3)) == 2
expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.marks == 6 and points(out) == 650 and restore(snapshot(out)) == out
}
expect {
    out = play(init(0), route_tutorial)
    out.phase == "won" and out.difficulty == 1 and out.marks == 4 and points(out) == 600 and restore(snapshot(out)) == out
}
expect {
    two = play(init(0), "xd")
    touching(two) == Bool.False and touching(play(two, "x")) and Str.contains(view(play(two, "x")), "Two lanterns touch.")
}
expect {
    m = play(init(0), "xdx")
    row_over(m) == [Bool.False, Bool.False, Bool.False, Bool.False, Bool.False, Bool.False] and play(m, "ddx").board == play(m, "dd").board
}
expect {
    m = play(init(0), "sxdx")
    row_over(m) == [Bool.False, Bool.True, Bool.False, Bool.False, Bool.False, Bool.False] and Str.contains(view(m), "  0 !\n")
}
expect play(init(0), "zz").board == init(0).board and play(init(0), "zz").marks == 0 and List.get(play(init(0), "z").board, 0) == Ok(2) and List.get(play(init(0), "zx").board, 0) == Ok(1)
expect play(init(0), "xx").board == init(0).board and play(init(0), "xx").marks == 2
expect play(init(0), "dddddddd").cx == 5 and play(init(0), "wa").path == "" and play(init(0), "dddx").path == "ddd"
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and harder.side == 7 and List.len(harder.board) == 49 and play(harder, "dv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect Str.contains(view(init(0)), "[.] .  . (1)(1) .   2\n . (2) .  . (1) .   0\n")
expect {
    won = play(init(0), route_zero)
    reset = update(won, 1, "reset")
    refused = update(won, 1, "x")
    reset.board == init(0).board and reset.path == "" and reset.phase == "in_progress" and reset.presses_total == 6
    and refused.board == won.board and refused.phase == "won" and Str.contains(refused.msg, "NOTICE:")
}
expect {
    reset = update(play(init(0), "vvx"), 1, "reset")
    reset.seed == 0 and reset.difficulty == 1 and reset.board == start(0, 1).board and reset.path == "" and reset.presses_total == 1 and restore(snapshot(reset)) == reset
}
expect init(95) == init(5) and restore(snapshot(play(init(5), "vxdz"))) == play(init(5), "vxdz")
expect Str.contains(restore("${snapshot(play(init(0), "x"))}q").msg, "NOTICE: that save was not recognised")
expect Str.contains(restore("LL1104").msg, "not recognised") and Str.contains(restore("LL1002").msg, "not recognised") and Str.contains(restore("LL1").msg, "not recognised") and Str.contains(restore("bad").msg, "not recognised") and restore("bad").seed == 0 and restore("bad").difficulty == 2
expect Str.contains(records(play(init(0), route_zero)), "\"p1\":650") and Str.contains(view(play(init(0), route_zero)), "Solved!")

# Hint jumps to the first dark switch, costs points, undoes cleanly;
# undo also reopens a won game, and next deals the following seed.
expect {
    m = init(0)
    hinted = update(m, 1, "hint")
    won = play(m, route_zero)
    hinted.cx == 2 and hinted.cy == 0 and hints_used(hinted) == 1
    and restore(snapshot(hinted)) == hinted
    and update(hinted, 1, "undo").path == "" and update(hinted, 1, "undo").hints_total == 1 and update(hinted, 1, "undo").undos_total == 1
    and points({ ..won, hints_total: 1 }) == 550
    and update(won, 1, "undo").phase == "in_progress"
    and update(won, 1, "next").seed == 1 and update(won, 1, "next").difficulty == 3
    and update(m, 1, "next").path == "" and Str.contains(update(m, 1, "next").msg, "NOTICE")
    and update(m, 1, "left").path == "" and Str.contains(update(m, 1, "left").msg, "edge")
    and update(m, 1, "right") == play(m, "d") and live_score(play(m, "ddx")) == 50
    and Str.contains(view(won), "Grade S") and Str.contains(view(m), "Buttons: [^] [<] [down] [>] [lantern] [dot] [level] [hint] [help]")
}

# Buttons, brackets, case and aliases canonicalise; extra words and
# unknown commands are refused with a NOTICE and change no state.
expect {
    m = init(0)
    bracketed = update(m, 1, " [HINT] ")
    extra = update(m, 1, "hint now")
    unknown = update(m, 1, "bogus")
    bracketed.cx == 2 and bracketed.hints_total == 1 and bracketed.path == "h"
    and extra.path == "" and extra.hints_total == 0 and Str.contains(extra.msg, "extra words")
    and unknown.path == "" and Str.contains(unknown.msg, "unknown command")
    and update(m, 1, "/Lantern").path == "x" and update(m, 1, " ").path == "x"
    and Str.contains(view(m), "GOAL:") and Str.contains(update(m, 1, "help").msg, "lantern presses")
    and Str.contains(view(play(m, "d")), "[level]") == Bool.False
    and Str.contains(update(play(m, "d"), 1, "level").msg, "locked")
    and Str.contains(update(play(m, "ddd"), 1, "lantern").msg, "window")
}

# Hint debt is capped at three and survives undo and reset; undo never
# refunds a press. h/u three times spends every hint, the fourth refuses.
expect {
    spent = play(init(0), "huhuhuh")
    pressed = update(play(init(0), "ddx"), 1, "undo")
    spent.hints_total == 3 and spent.path == "" and Str.contains(spent.msg, "no hints left")
    and update(spent, 1, "reset").hints_total == 3
    and pressed.marks == 0 and pressed.presses_total == 1 and pressed.undos_total == 1
    and restore(snapshot(pressed)) == pressed
    and snapshot(play(init(0), "ddx")) == "LL1102ddx"
    and Str.contains(restore("LL1102;99,0,0").msg, "not recognised")
}

# Losing: 18 lantern presses (3 per switch on Normal) toggling one dark
# square spends the budget. Next then deals an easier puzzle, reset
# retries the same seed with the press debt kept, undo cannot resurrect.
expect {
    lost = play(init(0), "xxxxxxxxxxxxxxxxxx")
    danger = play(init(0), "xxxxxxxxxxxxxxx")
    lost.phase == "lost" and lost.marks == 18 and grade(lost) == "F" and live_score(lost) == 0
    and Str.contains(view(lost), "DANGER: puzzle lost") and Str.contains(view(lost), "Buttons: [reset] [next] [help]")
    and Str.contains(view(danger), "DANGER: only 3 lantern presses left")
    and update(lost, 1, "next").seed == 1 and update(lost, 1, "next").difficulty == 1
    and update(lost, 1, "reset").seed == 0 and update(lost, 1, "reset").difficulty == 2
    and update(lost, 1, "reset").presses_total == 18 and update(lost, 1, "reset").phase == "in_progress"
    and Str.contains(update(lost, 1, "undo").msg, "lost") and Str.contains(update(lost, 1, "lantern").msg, "lost")
    and restore(snapshot(lost)) == lost
}

# A button-only solve of seed 0: the route_zero moves as button labels.
# Six presses, no hints: 500 + 25 * (12 - 6) = 650, grade S. Winning on
# Hard keeps Hard at the next seed; live score caps at 50 per switch.
expect {
    words = ["right", "right", "[lantern]", "right", "right", "right", "lantern", "down", "down", "left", "left", "left", "left", "left", "lantern", "down", "right", "right", "right", "right", "lantern", "down", "down", "left", "left", "left", "left", "lantern", "right", "right", "lantern"]
    won = List.fold(words, init(0), |m, word| update(m, 1, word))
    hard_next = update({ ..start(0, 3), phase: "won" }, 1, "next")
    won.phase == "won" and won.marks == 6 and points(won) == 650 and grade(won) == "S"
    and Str.contains(view(won), "Buttons: [next] [undo] [reset] [help]")
    and hard_next.seed == 1 and hard_next.difficulty == 3
    and live_score({ ..init(0), board: List.repeat(1, 36) }) == 300
}

# Oracle (R4.16): records() emits dynamic Cohort fields matching selected difficulty.
expect {
    m_easy = { ..init(1), difficulty: 1 }
    m_norm = { ..init(1), difficulty: 2 }
    m_hard = { ..init(1), difficulty: 3 }
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
}

expect {
    ar_init_rec = records(init(0))
    ar_won_rec = records(play(init(0), route_zero))
    ar_hint_rec = records(play(init(0), "h"))
    Str.contains(ar_init_rec, "\"app_result\"")
    and Str.contains(ar_init_rec, "\"app_id\":\"lantern-logic\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"completion\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_won_rec, "\"outcome\":\"won\"")
    and Str.contains(ar_hint_rec, "\"leaderboard_eligible\":false")
}
