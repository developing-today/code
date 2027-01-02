# Binairo: fill a grid with 0s and 1s.
#
# Every row and column holds as many 0s as 1s, no line has three equal
# squares side by side, and no two full rows (or two full columns) are the
# same. Easy and Normal are 6 by 6 with 18 and 12 givens; Hard is 8 by 8 with
# 24 givens. Each level has a bank of twelve puzzles with exactly one
# solution, and the seed picks a puzzle plus one of sixteen symmetries
# (transpose, flip rows, flip columns, swap 0 and 1), all of which keep the
# rules and the single solution.
#
# Squares are 0 for blank, 1 for a 0 and 2 for a 1. A line that breaks a rule
# is marked with ! as soon as it does. The puzzle is solved when every square
# is filled and no line is marked.
#
# Arcade loop: H jumps to a forced square (a hint, -15 pts), R/reset retries
# the same seed at the same level, V cycles level before play or after the
# run ends, and N after a win deals the next seed one level harder (after a
# loss, one level easier). Rejected presses are taped too (# given square,
# = already that value, uppercase WASD wall bump, v/n pressed too early,
# ? unknown key) so every press gets feedback, costs 5 pts, and counts
# toward the 900-input budget; the view declares the live button row.
import kit.Record
import kit.Tape
import lib.RocList
import primitives.Cohort

Model : {
    seed : U64, difficulty : U64, givens : List(U64), board : List(U64),
    cx : U64, cy : U64, marks : U64, phase : Str, path : Str,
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

easy_bank : List(Str)
easy_bank = [
    "1.1..1.1.0.....1.01..1.1.11..0100.10", "00.10.1.1.0.01.0..1.1.100....11....0",
    "1.01.00010..0...0..10.0.1.1.1.0..1..", "110.1.1.1....0...1..001...0..0001.11",
    "..01.01.0.1000.1..10...101....0...01", "11.01011010.0..0...0..00.1..1....1..",
    "....0.0.....11010.0.01.1..1.10.0.110", "11..100.1.1.10..0...0.10....0100..0.",
    "...0.01.0.1..0.1..011.01.0011.0..1..", "...01.0011.101.0.110...0....10.0...1",
    "1..10.11.....01..10.1.1.100..100.0..", "011..0..0..1.01.0.1.101...0.0.1.0.0.",
]

normal_bank : List(Str)
normal_bank = [
    "...0.0.01.01..100..1...0.....0......", "0....101.01.....00..1...0.00........",
    ".01..........00...010..0....0.1.0.0.", "0..10.......1...1.0.1....10....11.1.",
    "......10.11..0...0....0..100.0....0.", ".1...........0110.0..1.0....1..10..1",
    ".11..011......0...0..01.1.01........", "..00....1..1....1......0.10..100..1.",
    "1.1.....1.0..0..1....0100.11........", "0......01.1....1...0.1.1...01..1...1",
    "0..1..1.0....1.0...1..0.....0..110..", ".1.....1.0..0....1....11...10..011..",
]

hard_bank : List(Str)
hard_bank = [
    "......0..01..11...01.1..00.0...1....0.1001.1.1.....0.10...1..0..",
    "....010........1...0.101...1...001.1....1100...10..10....01....1",
    "...0110.01.0..0..10......01.1..1...1.11....0.0...1....0.1...1.1.",
    "..0..101..0...0..1...110..01....1.1...01....01..1..1..1.0....11.",
    "1..110.....11.0.01..0...0..01...1.....0....0......10..0.00.1..10",
    ".01.1.1.1......01......00.0.1....1.00.1..0....110..11.0.1......0",
    "11....1..1....10.....1..1..10....1..110...1..1..1.11...00..1..01",
    "...11......0.1.110..01..1.....1.0...1.110.1.........0.10.10.10..",
    "01.00..011..11...0.......0.1..1.1.0..001.....0...01.0....11.....",
    ".....110.0..0....00..0...11011..10......0...1.0..1..1.1.110.....",
    "..1.0.0.1.0..0.....1.1.0.0..0...0..01.1...00....00.101..0.....1.",
    "...0.0..10....1..110...11....1.....1...1..1...100..1.1..00.1.1.0",
]

side : U64 -> U64
side = |difficulty| if difficulty == 3 { 8 } else { 6 }

## The puzzle text for a level and seed, with '.' blank.
puzzle_text : U64, U64 -> List(U8)
puzzle_text = |seed, difficulty| {
    bank = if difficulty == 1 { easy_bank } else if difficulty == 2 { normal_bank } else { hard_bank }
    Str.to_utf8(List.get(bank, seed % 12) ?? "")
}

## Lays out puzzle `seed % 12` under symmetry `(seed / 12 + seed) % 16`.
deal : U64, U64 -> List(U64)
deal = |seed, difficulty| {
    n = side(difficulty)
    text = puzzle_text(seed, difficulty)
    variant = (seed / 12 + seed) % 16
    List.map(RocList.indices(n * n), |i| {
        r0 = i / n
        c0 = i % n
        r1 = if variant % 2 == 1 { c0 } else { r0 }
        c1 = if variant % 2 == 1 { r0 } else { c0 }
        r2 = if (variant / 2) % 2 == 1 { n - 1 - r1 } else { r1 }
        c2 = if (variant / 4) % 2 == 1 { n - 1 - c1 } else { c1 }
        ch = List.get(text, r2 * n + c2) ?? 46
        raw = if ch == 48 { 1 } else if ch == 49 { 2 } else { 0 }
        if variant >= 8 and raw != 0 { 3 - raw } else { raw }
    })
}

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    givens = deal(s, difficulty)
    { seed: s, difficulty, givens, board: givens, cx: 0, cy: 0, marks: 0, phase: "in_progress", path: "" }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- rules -----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

square_at : Model, U64 -> U64
square_at = |m, i| List.get(m.board, i) ?? 0

row_line : Model, U64 -> List(U64)
row_line = |m, r| {
    n = side(m.difficulty)
    List.map(RocList.indices(n), |c| square_at(m, r * n + c))
}

col_line : Model, U64 -> List(U64)
col_line = |m, c| {
    n = side(m.difficulty)
    List.map(RocList.indices(n), |r| square_at(m, r * n + c))
}

## Three equal squares in a row, or more than half of one symbol.
broken : List(U64), U64 -> Bool
broken = |line, n| {
    triple = List.any(RocList.indices(n - 2), |k| {
        a = List.get(line, k) ?? 0
        a != 0 and (List.get(line, k + 1) ?? 0) == a and (List.get(line, k + 2) ?? 0) == a
    })
    zeros = List.count_if(line, |v| v == 1)
    ones = List.count_if(line, |v| v == 2)
    triple or zeros > n / 2 or ones > n / 2
}

## A full line that matches another full line in the same direction.
twin : List(List(U64)), U64 -> Bool
twin = |lines, i| {
    line = List.get(lines, i) ?? []
    full = !List.any(line, |v| v == 0)
    full and List.any(List.map_with_index(lines, |other, j| j != i and other == line), |same| same)
}

bad_rows : Model -> List(Bool)
bad_rows = |m| {
    n = side(m.difficulty)
    lines = List.map(RocList.indices(n), |r| row_line(m, r))
    List.map(RocList.indices(n), |i| broken(List.get(lines, i) ?? [], n) or twin(lines, i))
}

bad_cols : Model -> List(Bool)
bad_cols = |m| {
    n = side(m.difficulty)
    lines = List.map(RocList.indices(n), |c| col_line(m, c))
    List.map(RocList.indices(n), |i| broken(List.get(lines, i) ?? [], n) or twin(lines, i))
}

any_bad : Model -> Bool
any_bad = |m| List.any(bad_rows(m), |b| b) or List.any(bad_cols(m), |b| b)

solved : Model -> Bool
solved = |m| !List.any(m.board, |v| v == 0) and !any_bad(m)

blanks : Model -> U64
blanks = |m| List.count_if(m.givens, |v| v == 0)

## Tape-derived counters: hints and rejected presses live in the path, so
## score and feedback replay exactly from a snapshot with no new fields.
hints_used : Model -> U64
hints_used = |m| List.count_if(Str.to_utf8(m.path), |b| b == 104)

invalid_count : Model -> U64
invalid_count = |m| List.count_if(Str.to_utf8(m.path), |b| List.contains([35, 61, 63, 65, 68, 83, 87, 110, 118], b))

last_code : Model -> U8
last_code = |m| List.last(Str.to_utf8(m.path)) ?? 0

moves_left : Model -> U64
moves_left = |m| {
    used = List.len(Str.to_utf8(m.path))
    if used >= max_path { 0 } else { max_path - used }
}

cursor_given : Model -> Bool
cursor_given = |m| (List.get(m.givens, m.cy * side(m.difficulty) + m.cx) ?? 0) != 0

## ---- play ----------------------------------------------------------------------

## A rejected press is taped under its own code, so the notice can name it
## and a crafted snapshot carrying the code in the wrong place fails the
## round-trip check in restore.
attempt : Model, Str -> Model
attempt = |m, code| Tape.capped({ ..m, path: "${m.path}${code}" }, max_path)

step : Model, Str -> Model
step = |m, key| {
    n = side(m.difficulty)
    room = if key == "w" { m.cy > 0 } else if key == "s" { m.cy < n - 1 } else if key == "a" { m.cx > 0 } else { m.cx < n - 1 }
    if !room {
        attempt(m, if key == "w" { "W" } else if key == "s" { "S" } else if key == "a" { "A" } else { "D" })
    } else {
        cx = if key == "a" { m.cx - 1 } else if key == "d" { m.cx + 1 } else { m.cx }
        cy = if key == "w" { m.cy - 1 } else if key == "s" { m.cy + 1 } else { m.cy }
        { ..m, cx, cy, path: "${m.path}${key}" }
    }
}

## X cycles blank, 0, 1 on a square that is not a given; 0, 1 and C
## (clear) set it directly, so a known square costs one press, not three.
## Setting a square to the value it already holds is not a mark.
mark_value : Model, U64, Str -> Model
mark_value = |m, value, key| {
    i = m.cy * side(m.difficulty) + m.cx
    if (List.get(m.givens, i) ?? 0) != 0 {
        attempt(m, "#")
    } else if square_at(m, i) == value {
        attempt(m, "=")
    } else {
        updated_board = List.set(m.board, i, value) ?? m.board
        marked = { ..m, board: updated_board, marks: m.marks + 1, path: "${m.path}${key}" }
        if solved(marked) { { ..marked, phase: "won" } } else { marked }
    }
}

mark : Model -> Model
mark = |m| mark_value(m, (square_at(m, m.cy * side(m.difficulty) + m.cx) + 1) % 3, "x")

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)

## ---- hint ----------------------------------------------------------------------

## Would putting `value` at square `i` break its row or column right now
## (triple, over-half, or a twin full line)?
trial_bad : Model, U64, U64 -> Bool
trial_bad = |m, i, value| {
    n = side(m.difficulty)
    trial = { ..m, board: List.set(m.board, i, value) ?? m.board }
    (List.get(bad_rows(trial), i / n) ?? Bool.False) or (List.get(bad_cols(trial), i % n) ?? Bool.False)
}

## 1 or 2 when only that value survives at blank `i`, 3 when both break a
## rule (an earlier square is wrong), 0 when both are still possible.
forced_value : Model, U64 -> U64
forced_value = |m, i|
    if square_at(m, i) != 0 { 0 }
    else if trial_bad(m, i, 1) and trial_bad(m, i, 2) { 3 }
    else if trial_bad(m, i, 1) { 2 }
    else if trial_bad(m, i, 2) { 1 }
    else { 0 }

first_square : Model, (U64 -> Bool) -> U64
first_square = |m, wanted| {
    total = side(m.difficulty) * side(m.difficulty)
    List.fold(RocList.indices(total), total, |acc, i| if acc != total { acc } else if wanted(i) { i } else { acc })
}

## H moves the cursor to the first forced square, else the first dead-end
## square, else the first blank; the notice then says what was found.
hint : Model -> Model
hint = |m| {
    n = side(m.difficulty)
    total = n * n
    forced = first_square(m, |i| forced_value(m, i) == 1 or forced_value(m, i) == 2)
    dead = first_square(m, |i| forced_value(m, i) == 3)
    blank = first_square(m, |i| square_at(m, i) == 0)
    target = if forced != total { forced } else if dead != total { dead } else if blank != total { blank } else { m.cy * n + m.cx }
    { ..m, cx: target % n, cy: target / n, path: "${m.path}h" }
}

## ---- update --------------------------------------------------------------------

## Keyboard, deck buttons and typed words all land on the same one-letter
## commands; the tape only ever stores the canonical letter (or a rejection
## code), so old snapshots replay unchanged.
canonical : Str -> Str
canonical = |key|
    if key == "W" or key == "up" or key == "ArrowUp" { "w" }
    else if key == "A" or key == "left" or key == "ArrowLeft" { "a" }
    else if key == "S" or key == "down" or key == "ArrowDown" { "s" }
    else if key == "D" or key == "right" or key == "ArrowRight" { "d" }
    else if key == "X" or key == "cycle" or key == "space" or key == "enter" { "x" }
    else if key == "C" or key == "clear" { "c" }
    else if key == "H" or key == "hint" or key == "help" { "h" }
    else if key == "V" or key == "level" { "v" }
    else if key == "N" or key == "next" { "n" }
    else if key == "R" or key == "restart" or key == "reset" { "r" }
    else { key }

## After a win the next seed is one level harder (Hard stays Hard); after a
## loss it is one level easier (Easy stays Easy). Either way a fresh deal.
next_puzzle : Model -> Model
next_puzzle = |m| {
    difficulty =
        if m.phase == "won" { if m.difficulty < 3 { m.difficulty + 1 } else { 3 } }
        else if m.difficulty > 1 { m.difficulty - 1 }
        else { 1 }
    start(m.seed + 1, difficulty)
}

id_cohort_spec : Model -> Cohort.Spec
id_cohort_spec = |m|
    Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else if m.difficulty == 3 { "hard" } else { "insane" })

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => {
                next_d = if d == "easy" { 1 } else if d == "normal" { 2 } else if d == "hard" { 3 } else { 4 }
                { ..m, difficulty: next_d }
            }
            Err(_) => id_cohort_base_update(m, pid, raw)
        }
    } else {
        id_cohort_base_update(m, pid, raw)
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, _pid, raw| {
    key = canonical(raw)
    if key == "r" { start(m.seed, m.difficulty) }
    else if m.phase != "in_progress" {
        if key == "n" { next_puzzle(m) }
        else if key == "v" { start(m.seed, 1 + m.difficulty % 3) }
        else { m }
    }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "v" or key == "n" { attempt(m, key) }
    else if key == "h" { capped(hint(m)) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { capped(step(m, key)) }
    else if key == "x" { capped(mark(m)) }
    else if key == "0" { capped(mark_value(m, 1, "0")) }
    else if key == "1" { capped(mark_value(m, 2, "1")) }
    else if key == "c" { capped(mark_value(m, 0, "c")) }
    else if key == "#" and cursor_given(m) { attempt(m, "#") }
    # "=" is taped for re-setting any value, blank included (C on a blank),
    # so replay accepts it on any non-given square; on a given it is crafted.
    else if key == "=" and !cursor_given(m) { attempt(m, "=") }
    else { attempt(m, "?") }
}

wants : Model -> Str
wants = |_m| "{}"

## Live arcade score: every filled blank earns, every broken line costs,
## so the score moves on every press instead of only appearing at the win.
## The win bonus still rewards finishing under par marks. Hints cost 15
## and rejected presses 5, in play and off the final score alike.
points : Model -> U64
points = |m| {
    par = 2 * blanks(m)
    base =
        if m.phase == "won" {
            if m.marks >= par { 500 } else { 500 + 10 * (par - m.marks) }
        } else {
            filled = blanks(m) - List.count_if(m.board, |v| v == 0)
            bad = List.count_if(bad_rows(m), |b| b) + List.count_if(bad_cols(m), |b| b)
            earned = filled * 10
            fined = bad * 25
            if earned > fined { earned - fined } else { 0 }
        }
    costs = 15 * hints_used(m) + 5 * invalid_count(m)
    if base > costs { base - costs } else { 0 }
}

## Rows and columns that are full and break no rule: progress to cheer.
clean_lines : Model -> U64
clean_lines = |m| {
    n = side(m.difficulty)
    rows = List.count_if(RocList.indices(n), |r| !List.any(row_line(m, r), |v| v == 0) and !(List.get(bad_rows(m), r) ?? Bool.False))
    cols = List.count_if(RocList.indices(n), |c| !List.any(col_line(m, c), |v| v == 0) and !(List.get(bad_cols(m), c) ?? Bool.False))
    rows + cols
}

## ---- view ----------------------------------------------------------------------

glyph : U64 -> Str
glyph = |v| if v == 1 { "0" } else if v == 2 { "1" } else { "." }

cell_text : Model, U64, U64 -> Str
cell_text = |m, r, c| {
    i = r * side(m.difficulty) + c
    v = glyph(square_at(m, i))
    if c == m.cx and r == m.cy { "[${v}]" }
    else if (List.get(m.givens, i) ?? 0) != 0 { "(${v})" }
    else { " ${v} " }
}

board : Model -> Str
board = |m| {
    n = side(m.difficulty)
    rows = bad_rows(m)
    cols = bad_cols(m)
    lines = List.map(RocList.indices(n), |r| {
        cells = Str.join_with(List.map(RocList.indices(n), |c| cell_text(m, r, c)), "")
        if (List.get(rows, r) ?? Bool.False) { "${cells} !" } else { cells }
    })
    footer = Str.join_with(List.map(cols, |b| if b { " ! " } else { "   " }), "")
    Str.join_with(List.append(lines, footer), "\n")
}

## What the hint press found at the cursor it moved to.
hint_notice : Model -> Str
hint_notice = |m| {
    i = m.cy * side(m.difficulty) + m.cx
    forced = forced_value(m, i)
    if forced == 1 or forced == 2 {
        must = glyph(forced)
        "Hint (-15 pts): this square must be ${must} - press ${must}."
    } else if forced == 3 {
        "Hint (-15 pts): both 0 and 1 break a line here, so an earlier square is wrong. Clear a square in a ! line."
    } else if square_at(m, i) == 0 {
        row = row_line(m, m.cy)
        col = col_line(m, m.cx)
        rz = List.count_if(row, |v| v == 1).to_str()
        ro = List.count_if(row, |v| v == 2).to_str()
        cz = List.count_if(col, |v| v == 1).to_str()
        co = List.count_if(col, |v| v == 2).to_str()
        "Hint (-15 pts): no forced square yet. This row holds ${rz} zeros and ${ro} ones; this column ${cz} zeros and ${co} ones."
    } else {
        "Hint (-15 pts): the board is full, so fix the ! lines - C clears a square."
    }
}

## The message line is worked out from the state, so a replay shows the same.
## A rejected press (last tape code) is named first: no press is silent.
notice : Model -> Str
notice = |m| {
    i = m.cy * side(m.difficulty) + m.cx
    code = last_code(m)
    bad = List.count_if(bad_rows(m), |b| b) + List.count_if(bad_cols(m), |b| b)
    left = List.count_if(m.board, |v| v == 0)
    if m.phase == "won" { "Solved! Every row and column balances. N deals the next puzzle harder, R replays this one, V changes level." }
    else if m.phase == "lost" { "Out of moves. R retries this puzzle, N deals the next one easier, V changes level." }
    else if code == 35 { "That square is a given - it cannot change. Move to a blank square." }
    else if code == 61 { "Already set that way - no mark spent. X cycles, C clears." }
    else if code == 63 { "Unknown key. Use the buttons below, or type hint, next, restart or level." }
    else if code == 87 or code == 65 or code == 83 or code == 68 { "Edge of the board - the cursor cannot go that way." }
    else if code == 118 { "Level is locked once play starts. R restarts, then V changes level." }
    else if code == 110 { "No next puzzle yet - solve this one first, or R to restart it." }
    else if code == 104 { hint_notice(m) }
    else if left == 0 and bad > 0 { "Full but broken: change squares in the ! lines (C clears) - no need to restart." }
    else if bad > 0 { "Danger: ${bad.to_str()} line(s) break a rule where ! shows. Fix them before filling more." }
    else if forced_value(m, i) == 3 { "Dead end at the cursor: both 0 and 1 break a rule, so an earlier square is wrong." }
    else if moves_left(m) <= 150 { "Danger: only ${moves_left(m).to_str()} inputs left before the run is lost." }
    else if clean_lines(m) > 0 { "${clean_lines(m).to_str()} line(s) complete and clean. Keep going!" }
    else if m.path == "" { "Fill every blank with 0 or 1. H finds a forced square if you are stuck." }
    else if cursor_given(m) { "That square is part of the puzzle." }
    else { "No three alike in a line, equal counts, no twin lines." }
}

## The declared button row: exactly the presses that do something now, so
## the default-controls deck, text box and Quake terminal all offer the
## same live controls the keyboard has.
buttons : Model -> Str
buttons = |m|
    if m.phase == "won" { "Buttons: [N Next harder] [R Replay] [V Level]" }
    else if m.phase == "lost" { "Buttons: [R Retry] [N Next easier] [V Level]" }
    else if m.path == "" { "Buttons: [W] [A] [S] [D] [0] [1] [X Cycle] [C Clear] [H Hint -15] [V Level] [R Restart]" }
    else { "Buttons: [W] [A] [S] [D] [0] [1] [X Cycle] [C Clear] [H Hint -15] [R Restart]" }

view : Model -> Str
view = |m| {
    n = side(m.difficulty)
    left = List.count_if(m.board, |v| v == 0)
    par = 2 * blanks(m)
    puzzle = (m.seed + 1).to_str()
    goal = "Goal: fill ${blanks(m).to_str()} blanks - equal 0/1 in every line, no triples, no twin lines. Par ${par.to_str()} marks."
    danger = if m.phase == "in_progress" and moves_left(m) <= 150 { "  DANGER" } else { "" }
    status = "Blank ${left.to_str()}  Marks ${m.marks.to_str()}/${par.to_str()}  Clean lines ${clean_lines(m).to_str()}/${(2 * n).to_str()}  Hints ${hints_used(m).to_str()}  Moves left ${moves_left(m).to_str()}${danger}"
    "BINAIRO  ${level(m)}  Puzzle ${puzzle}/90  ${points(m).to_str()} pts\n${goal}\n${board(m)}\n${status}\n${notice(m)}\n${buttons(m)}\nKeys/text: WASD or arrows, 0 1 X C H V R N, or hint/next/restart/level"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), id_cohort_spec(m))

id_raw_records : Model -> Str
id_raw_records = |m| {
    ar_lvl = level(m)
    ar_pts = points(m).to_str()
    ar_hints = hints_used(m)
    ar_elig_json = if ar_hints == 0 { "true" } else { "false" }
    ar_summary = "Binairo ${m.phase} on ${ar_lvl}, ${ar_pts} points"
    ar_result = "{\"app_id\":\"binairo\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${ar_pts},\"outcome\":\"${m.phase}\",\"leaderboard_eligible\":${ar_elig_json},\"level\":\"${ar_lvl}\",\"difficulty\":${m.difficulty.to_str()},\"moves\":${m.marks.to_str()},\"hints\":${ar_hints.to_str()},\"summary\":\"${ar_summary}\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${ar_pts},\"p1\":${ar_pts},\"marks\":${m.marks.to_str()},\"blanks\":${blanks(m).to_str()},\"hints\":${ar_hints.to_str()},\"invalid\":${invalid_count(m).to_str()},\"app_result\":${ar_result}}"
}

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# The header holds the seed and the level; the tape holds every input,
# accepted or rejected, so restore rebuilds the deal, the cursor, every
# mark and the last feedback. Legacy tapes (accepted moves only, same BN1
# header) replay identically; new codes (h, #, =, ?, uppercase wall bumps,
# early v/n) are additive, and a code taped where it could not have
# happened fails the round-trip check and falls back to init(0).
snapshot : Model -> Str
snapshot = |m| Tape.write("BN1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "BN1", { seeds: seed_count, levels: 3, budget: max_path }, start, |m, key| update(m, 1, key), snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal, solved square by square.
route_zero : Str
route_zero = "xxdxxdxddxxasxxaaaxsxxdxddddxxasxxaxxaxaaxsxxdxdxxdxdxxdsxxaxaxxaxaxxax"

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.marks == 38 and points(out) == 600 and restore(snapshot(out)) == out
}
expect deal(0, 2) == [0, 0, 0, 1, 0, 1, 0, 1, 2, 0, 1, 2, 0, 0, 2, 1, 1, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]
expect List.take_first(deal(5, 3), 16) == [0, 1, 1, 0, 0, 2, 0, 1, 2, 0, 0, 0, 2, 2, 1, 0] and List.fold(deal(5, 3), 0, |a, v| a + v) == 37
expect List.fold(deal(7, 1), 0, |a, v| a + v) == 26 and blanks(start(0, 3)) == 40 and blanks(start(0, 1)) == 18 and blanks(init(0)) == 24
expect Str.contains(view(init(0)), "[.] .  . (0) . (0)\n . (0)(1) . (0)(1)\n .  . (1)(0)(0) . \n . (1) .  .  . (0)\n .  .  .  .  . (0)\n .  .  .  .  .  . \n                  \n")
expect {
    over_full = play(init(0), "xdx")
    bad_rows(over_full) == [Bool.True, Bool.False, Bool.False, Bool.False, Bool.False, Bool.False] and !List.any(bad_cols(over_full), |b| b) and Str.contains(view(over_full), " 0 [0] . (0) . (0) !\n")
}
expect play(init(0), "xxx").board == init(0).board and play(init(0), "xxx").marks == 3
expect play(init(0), "dddx").path == "ddd#" and play(init(0), "wa").path == "WA" and play(init(0), "dddddddd").cx == 5
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and List.len(harder.board) == 64 and play(harder, "dv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "x") == play(init(0), route_zero)
expect init(95) == init(5) and restore(snapshot(play(init(5), "vxd"))) == play(init(5), "vxd")
expect restore("BN1102xq") == init(0)
expect restore("BN1104") == init(0) and restore("BN1002") == init(0) and restore("BN1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"") and Str.contains(view(play(init(0), route_zero)), "Solved!")
# Direct entry, live score and clean-line feedback.
expect (List.get(play(init(0), "1").board, 0) ?? 0) == 2 and play(init(0), "11").marks == 1 and play(init(0), "10").marks == 2
expect play(init(0), "1c").board == init(0).board and play(init(0), "10dc").path == "10d=" and restore(snapshot(play(init(0), "10dc"))) == play(init(0), "10dc")
expect points(init(0)) == 0 and points(play(init(0), "x")) == 10 and clean_lines(init(0)) == 0
expect clean_lines(play(init(0), route_zero)) == 12 and points(play(init(0), "xdx")) == 0
# Goal line, declared buttons, and danger feedback.
expect Str.contains(view(init(0)), "Goal: fill 24 blanks") and Str.contains(view(init(0)), "Buttons: [W] [A] [S] [D] [0] [1] [X Cycle] [C Clear] [H Hint -15] [V Level] [R Restart]")
expect !Str.contains(view(play(init(0), "x")), "[V Level]") and Str.contains(view(play(init(0), "xd0")), "Danger: 1 line(s) break a rule") and points(play(init(0), "xd0")) == 0
# Hint finds the forced square, costs 15, and replays from its snapshot.
expect {
    hinted = play(init(0), "h")
    hinted.cx == 2 and hinted.cy == 0 and Str.contains(view(hinted), "must be 0")
    and play(init(0), "h0").marks == 1 and points(play(init(0), "h0aa1")) == 5
    and restore(snapshot(hinted)) == hinted and update(init(0), 1, "hint") == hinted
}
# No press is silent: wall, given, already-set, unknown, locked level, early next.
expect Str.contains(view(play(init(0), "wa")), "Edge of the board") and Str.contains(view(play(init(0), "dddx")), "given")
expect play(init(0), "11").path == "1=" and points(play(init(0), "11")) == 5 and Str.contains(view(play(init(0), "11")), "Already set")
expect play(init(0), "q").path == "?" and Str.contains(view(play(init(0), "q")), "Unknown key")
expect play(init(0), "xv").difficulty == 2 and Str.contains(view(play(init(0), "xv")), "Level is locked")
expect Str.contains(view(play(init(0), "n")), "No next puzzle yet") and restore(snapshot(play(init(0), "waq"))) == play(init(0), "waq")
# Aliases for deck, text box and terminal; restart keeps seed and level.
expect update(init(0), 1, "D").cx == 1 and update(init(0), 1, "right").cx == 1 and update(play(init(0), "vx"), 1, "reset") == start(0, 3)
expect update(play(start(0, 3), "x"), 1, "restart") == start(0, 3) and update(play(init(0), "x"), 1, "r") == init(0)
# Win to completion, then next escalates, replay and level-change stay live.
expect {
    won = play(init(0), route_zero)
    next = update(won, 1, "n")
    won.phase == "won" and Str.contains(view(won), "[N Next harder]")
    and next.seed == 1 and next.difficulty == 3 and List.len(next.board) == 64 and next.phase == "in_progress" and next.path == ""
    and update(won, 1, "r") == init(0) and update(won, 1, "v") == start(0, 3)
    and update({ ..won, difficulty: 3 }, 1, "n").difficulty == 3
}
# Lose to completion at the 900-input cap, then retry, next-easier, level.
expect {
    lost = List.fold(List.repeat("da", 450), init(0), |m, keys| play(m, keys))
    lost.phase == "lost" and moves_left(lost) == 0 and points(lost) == 0 and restore(snapshot(lost)) == lost
    and Str.contains(view(lost), "[R Retry]") and update(lost, 1, "r") == init(0)
    and update(lost, 1, "n") == start(1, 1) and update(lost, 1, "v") == start(0, 3)
    and update({ ..lost, difficulty: 1 }, 1, "n").difficulty == 1
}
expect {
    tired = List.fold(List.repeat("da", 400), init(0), |m, keys| play(m, keys))
    tired.phase == "in_progress" and moves_left(tired) == 100 and Str.contains(view(tired), "DANGER")
    and Str.contains(view(tired), "only 100 inputs left")
}
# Legacy tapes restore as before; misplaced new codes are crafted and rejected.
expect restore("BN1102x") == play(init(0), "x") and restore("BN1103") == start(0, 3) and restore("BN1102h") == play(init(0), "h")
expect restore("BN1102x#") == init(0) and restore("BN1102D") == init(0) and restore("BN1102${route_zero}n") == init(0)

# Dynamic Cohort: selecting difficulty updates emitted board_variant and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

expect {
    ar_init_rec = records(init(0))
    ar_won_rec = records(play(init(0), route_zero))
    ar_hint_rec = records(play(init(0), "h"))
    Str.contains(ar_init_rec, "\"app_result\"")
    and Str.contains(ar_init_rec, "\"app_id\":\"binairo\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"completion\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_won_rec, "\"outcome\":\"won\"")
    and Str.contains(ar_hint_rec, "\"leaderboard_eligible\":false")
}
