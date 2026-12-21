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
Model : {
    seed : U64, difficulty : U64, side : U64, truth : List(U64), windows : List(U64),
    row_clues : List(U64), col_clues : List(U64), board : List(U64),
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

indices : U64 -> List(U64)
indices = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

gap : U64, U64 -> U64
gap = |a, b| if a > b { a - b } else { b - a }

total : List(U64) -> U64
total = |xs| List.fold(xs, 0, |a, v| a + v)

Draw : { rng : U64, index : U64 }

## Park-Miller draws, rejecting the top sliver so every index is equally likely.
sample : U64, U64 -> Draw
sample = |rng, span| {
    next_rng = (rng * 48271) % 2147483647
    raw = next_rng - 1
    if raw >= 2147483646 - (2147483646 % span) {
        sample(next_rng, span)
    } else { { rng: next_rng, index: raw % span } }
}

## ---- puzzles -----------------------------------------------------------------

Puzzle : { side : U64, row_clues : List(U64), col_clues : List(U64), windows : List(U64) }

side_of : U64 -> U64
side_of = |difficulty| if difficulty == 1 { 5 } else if difficulty == 2 { 6 } else { 7 }

## The squares around square i, corners included.
around : U64, U64 -> List(U64)
around = |n, i| List.keep_if(indices(n * n), |j| j != i and gap(j / n, i / n) <= 1 and gap(j % n, i % n) <= 1)

## How many of the squares around i are set in a 0/1 grid.
lit_around : U64, List(U64), U64 -> U64
lit_around = |n, grid, i| List.fold(around(n, i), 0, |a, j| a + (List.get(grid, j) ?? 0))

Clues : { rows : List(U64), cols : List(U64) }

clues_of : U64, List(U64) -> Clues
clues_of = |n, grid| {
    rows = List.map(indices(n), |r| total(List.sublist(grid, { start: r * n, len: n })))
    cols = List.map(indices(n), |c| List.fold(indices(n), 0, |a, r| a + (List.get(grid, r * n + c) ?? 0)))
    { rows, cols }
}

## Every row pattern with no two switches side by side.
patterns : U64 -> List(List(U64))
patterns = |n| List.fold(indices(n), [[]], |acc, _k| List.fold(acc, [], |out, p| {
    with_off = List.append(out, List.append(p, 0))
    if (List.last(p) ?? 0) == 0 { List.append(with_off, List.append(p, 1)) } else { with_off }
}))

## A row that touches no switch of the row above it, straight or diagonal.
clear_of : List(U64), List(U64), U64 -> Bool
clear_of = |above, p, n| !List.any(indices(n), |c| {
    is_on = List.get(p, c) ?? 0
    left = if c > 0 { List.get(above, c - 1) ?? 0 } else { 0 }
    right = List.get(above, c + 1) ?? 0
    is_on == 1 and (left == 1 or right == 1 or (List.get(above, c) ?? 0) == 1)
})

## Every window in row r agrees with the grid, whose rows reach past r.
windows_hold : Puzzle, List(U64), U64 -> Bool
windows_hold = |pz, grid, r| {
    n = pz.side
    !List.any(indices(n), |c| {
        w = List.get(pz.windows, r * n + c) ?? 0
        w != 0 and lit_around(n, grid, r * n + c) + 1 != w
    })
}

fits : Puzzle, List(U64), List(U64), U64, List(U64) -> Bool
fits = |pz, grid, colsum, r, p| {
    n = pz.side
    count_ok = total(p) == (List.get(pz.row_clues, r) ?? 0)
    dark_windows = !List.any(indices(n), |c| (List.get(p, c) ?? 0) == 1 and (List.get(pz.windows, r * n + c) ?? 0) != 0)
    above = if r > 0 { List.sublist(grid, { start: (r - 1) * n, len: n }) } else { [] }
    cols_ok = !List.any(indices(n), |c| (List.get(colsum, c) ?? 0) + (List.get(p, c) ?? 0) > (List.get(pz.col_clues, c) ?? 0))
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
        d = sample(acc.rng, n * n)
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
        d = sample(rng, n * n)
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
tutorial_truth = List.map(indices(25), |i| if i == 1 or i == 8 or i == 15 or i == 22 { 1 } else { 0 })

Dealt : { truth : List(U64), puzzle : Puzzle }

deal : U64, U64 -> Dealt
deal = |seed, difficulty| {
    n = side_of(difficulty)
    if difficulty == 1 {
        truth = tutorial_truth
        clues = clues_of(n, truth)
        windows = List.map(indices(n * n), |i| if i == 6 or i == 12 { lit_around(n, truth, i) + 1 } else { 0 })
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
    List.any(indices(m.side * m.side), |i| (List.get(lit, i) ?? 0) == 1 and lit_around(m.side, lit, i) > 0)
}

## A window with more lanterns around it than it shows.
window_over : Model, U64 -> Bool
window_over = |m, i| {
    w = List.get(m.windows, i) ?? 0
    w != 0 and lit_around(m.side, lamps(m), i) + 1 > w
}

any_over : Model -> Bool
any_over = |m| List.any(row_over(m), |b| b) or List.any(col_over(m), |b| b) or List.any(indices(m.side * m.side), |i| window_over(m, i))

switches : Model -> U64
switches = |m| total(m.truth)

window_count : Model -> U64
window_count = |m| List.count_if(m.windows, |w| w != 0)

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
        { ..m, cx, cy, path: "${m.path}${key}" }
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
        marked = { ..m, board, marks: counted, path: "${m.path}${key}" }
        if lamps(marked) == m.truth { { ..marked, phase: "won" } } else { marked }
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost" } } else { m }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { start(m.seed, m.difficulty) }
    else if m.phase != "in_progress" { m }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { capped(step(m, key)) }
    else if key == "x" or key == "z" { capped(mark(m, key)) }
    else { m }

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

## 500 for a solve, plus 25 for every lantern press under twice the switch count.
points : Model -> U64
points = |m| {
    par = 2 * switches(m)
    if m.phase != "won" { 0 } else if m.marks >= par { 500 } else { 500 + 25 * (par - m.marks) }
}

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
    lines = List.map(indices(n), |r| {
        cells = Str.join_with(List.map(indices(n), |c| cell_text(m, r, c)), "")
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
    if m.phase == "won" { "Solved! Every lantern is lit." }
    else if m.phase == "lost" { "Out of moves. Reset to retry." }
    else if touching(m) { "Two lanterns touch. Switches never do." }
    else if any_over(m) { "Too many lanterns where ! shows." }
    else if m.path == "" { "Light a lantern on every hidden switch. Numbers count switches per row and column." }
    else if (List.get(m.windows, i) ?? 0) != 0 { "A window: no switch, and it counts the switches around it." }
    else { "Switches never touch, not even at corners." }
}

view : Model -> Str
view = |m| {
    lit = total(lamps(m))
    hint = if m.path == "" { "WASD move  X lantern  Z dot  V level before play" } else { "WASD move  X lantern  Z dot" }
    "LANTERN LOGIC  ${level_name(m)}  ${points(m).to_str()} pts\n${grid_text(m)}\nLanterns ${lit.to_str()} of ${switches(m).to_str()}  Presses ${m.marks.to_str()}\n${notice(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| {
    pts = points(m).to_str()
    result = "{\"app_id\":\"lantern-logic\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Lantern Logic ${m.phase} on ${level_name(m)}, ${pts} points\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${pts},\"p1\":${pts},\"marks\":${m.marks.to_str()},\"switches\":${switches(m).to_str()},\"windows\":${window_count(m).to_str()},\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |state, b| update(state, 1, as_text([b])))

# The header holds the seed and the level; the tape holds every accepted
# input, so restore deals the same puzzle and replays every mark.
snapshot : Model -> Str
snapshot = |m| "LL1${(m.seed + 10).to_str()}${m.difficulty.to_str()}${m.path}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 6 or List.len(bytes) > 6 + max_path or List.take_first(bytes, 3) != Str.to_utf8("LL1") {
        init(0)
    } else {
        seed = U64.from_str(as_text(List.sublist(bytes, { start: 3, len: 2 }))) ?? 0
        difficulty = U64.from_str(as_text(List.sublist(bytes, { start: 5, len: 1 }))) ?? 0
        if seed < 10 or seed >= 10 + seed_count or difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            replay = play(start(seed - 10, difficulty), as_text(List.drop_first(bytes, 6)))
            if snapshot(replay) == text { replay } else { init(0) }
        }
    }
}

## ---- tests -------------------------------------------------------------------

lit_cells : List(U64) -> List(U64)
lit_cells = |grid| List.keep_if(indices(List.len(grid)), |i| (List.get(grid, i) ?? 0) == 1)

set_cells : List(U64) -> List(U64)
set_cells = |cells| List.keep_if(indices(List.len(cells)), |i| (List.get(cells, i) ?? 0) != 0)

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
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "x") == play(init(0), route_zero)
expect update(play(init(0), "vvx"), 1, "reset") == start(0, 1)
expect init(95) == init(5) and restore(snapshot(play(init(5), "vxdz"))) == play(init(5), "vxdz")
expect restore("${snapshot(play(init(0), "x"))}q") == init(0)
expect restore("LL1104") == init(0) and restore("LL1002") == init(0) and restore("LL1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"p1\":650") and Str.contains(view(play(init(0), route_zero)), "Solved!")
