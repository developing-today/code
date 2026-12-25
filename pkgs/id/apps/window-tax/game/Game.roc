# Window Tax: board up windows without leaving a tenant in the dark.
#
# The assessor taxes every window on the facade, so some rooms must be
# shuttered. The number beside each row and under each column says how many
# rooms it shutters, and no two shuttered rooms share a wall (corners may
# touch). Tenants live in some rooms. A tenant's room is never shuttered, and
# its number says how many of its four diagonals reach open sky: a diagonal
# runs from the room to the edge of the facade, and any shuttered room on it
# blocks it. Every tenant keeps at least one clear diagonal.
#
# The Tutorial is one fixed 5 by 5 facade with exactly one solution. Normal
# (6 by 6, eight shutters) and Hard (7 by 7, eleven shutters) are dealt from
# the seed: the shutters go down first, then tenants move in one at a time
# until a solver finds exactly one solution.
#
# Board squares are 0 for open, 1 for a shutter and 2 for a dot, a note that
# the room stays open. Tenants are 0 for none, else their clear diagonals.
#
# The assessor keeps a ledger: shuttering a room that should stay lit is a
# strike, and three strikes lose the facade. Hints shutter a true room at
# three presses each, at most three hints a facade. A solve is graded S
# (perfect presses, no strikes or hints) down to D; a loss is grade F.
# Next after a solve deals a harder facade (Tutorial, then Normal, then
# Hard); next after a loss deals a fresh facade at the same level.
import kit.Record
import kit.Tape
import rng.Rng
import lib.RocList

Model : {
    seed : U64, difficulty : U64, side : U64, truth : List(U64), tenants : List(U64),
    row_clues : List(U64), col_clues : List(U64), board : List(U64),
    cx : U64, cy : U64, marks : U64, phase : Str, path : Str,
    strikes : U64, hints : U64, show_help : Bool, legacy : Bool, last : Str,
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

max_strikes : U64
max_strikes = 3

max_hints : U64
max_hints = 3

total : List(U64) -> U64
total = |xs| List.fold(xs, 0, |a, v| a + v)


## ---- light ------------------------------------------------------------------

# A diagonal from (r, c) is 0 when it reaches the edge clear, 1 when a shutter
# blocks it, and 2 when it runs into a row at or past `upto` that is not
# placed yet. Downward diagonals are the only ones that can do that.
walk : U64, List(U64), U64, U64, Bool, Bool, U64 -> U64
walk = |n, grid, r, c, up, left, upto| {
    at_edge = (up and r == 0) or (!up and r + 1 >= n) or (left and c == 0) or (!left and c + 1 >= n)
    if at_edge {
        0
    } else {
        nr = if up { r - 1 } else { r + 1 }
        nc = if left { c - 1 } else { c + 1 }
        if !up and nr >= upto {
            2
        } else if (List.get(grid, nr * n + nc) ?? 0) == 1 {
            1
        } else { walk(n, grid, nr, nc, up, left, upto) }
    }
}

rays : U64, List(U64), U64, U64 -> List(U64)
rays = |n, grid, i, upto| {
    r = i / n
    c = i % n
    [walk(n, grid, r, c, Bool.True, Bool.True, upto), walk(n, grid, r, c, Bool.True, Bool.False, upto),
     walk(n, grid, r, c, Bool.False, Bool.True, upto), walk(n, grid, r, c, Bool.False, Bool.False, upto)]
}

## How many of the four diagonals from room i reach the edge clear.
daylight : U64, List(U64), U64 -> U64
daylight = |n, grid, i| List.count_if(rays(n, grid, i, n), |s| s == 0)

## ---- puzzles ------------------------------------------------------------------

Puzzle : { side : U64, row_clues : List(U64), col_clues : List(U64), tenants : List(U64) }

side_of : U64 -> U64
side_of = |difficulty| if difficulty == 1 { 5 } else if difficulty == 2 { 6 } else { 7 }

shutters_of : U64 -> U64
shutters_of = |difficulty| if difficulty == 1 { 5 } else if difficulty == 2 { 8 } else { 11 }

## The rooms that share a wall with room i.
walls : U64, U64 -> List(U64)
walls = |n, i| {
    r = i / n
    c = i % n
    up = if r > 0 { [i - n] } else { [] }
    down = if r + 1 < n { [i + n] } else { [] }
    west = if c > 0 { [i - 1] } else { [] }
    east = if c + 1 < n { [i + 1] } else { [] }
    List.concat(List.concat(up, down), List.concat(west, east))
}

shut_beside : U64, List(U64), U64 -> U64
shut_beside = |n, grid, i| List.fold(walls(n, i), 0, |a, j| a + (List.get(grid, j) ?? 0))

Clues : { rows : List(U64), cols : List(U64) }

clues_of : U64, List(U64) -> Clues
clues_of = |n, grid| {
    rows = List.map(RocList.indices(n), |r| total(List.sublist(grid, { start: r * n, len: n })))
    cols = List.map(RocList.indices(n), |c| List.fold(RocList.indices(n), 0, |a, r| a + (List.get(grid, r * n + c) ?? 0)))
    { rows, cols }
}

## Every row pattern with no two shutters side by side.
patterns : U64 -> List(List(U64))
patterns = |n| List.fold(RocList.indices(n), [[]], |acc, _k| List.fold(acc, [], |out, p| {
    with_off = List.append(out, List.append(p, 0))
    if (List.last(p) ?? 0) == 0 { List.append(with_off, List.append(p, 1)) } else { with_off }
}))

## Every tenant placed so far can still see exactly its number of diagonals.
tenants_hold : Puzzle, List(U64), U64 -> Bool
tenants_hold = |pz, grid, upto| {
    n = pz.side
    !List.any(RocList.indices(upto * n), |i| {
        want = List.get(pz.tenants, i) ?? 0
        if want == 0 {
            Bool.False
        } else {
            states = rays(n, grid, i, upto)
            low = List.count_if(states, |s| s == 0)
            high = List.count_if(states, |s| s != 1)
            want < low or want > high
        }
    })
}

fits : Puzzle, List(U64), List(U64), U64, List(U64) -> Bool
fits = |pz, grid, colsum, r, p| {
    n = pz.side
    count_ok = total(p) == (List.get(pz.row_clues, r) ?? 0)
    open_tenants = !List.any(RocList.indices(n), |c| (List.get(p, c) ?? 0) == 1 and (List.get(pz.tenants, r * n + c) ?? 0) != 0)
    apart = r == 0 or !List.any(RocList.indices(n), |c| (List.get(p, c) ?? 0) == 1 and (List.get(grid, (r - 1) * n + c) ?? 0) == 1)
    cols_ok = !List.any(RocList.indices(n), |c| (List.get(colsum, c) ?? 0) + (List.get(p, c) ?? 0) > (List.get(pz.col_clues, c) ?? 0))
    count_ok and open_tenants and apart and cols_ok and tenants_hold(pz, List.concat(grid, p), r + 1)
}

## Counts solutions row by row, stopping at two.
count_rows : Puzzle, List(List(U64)), List(U64), List(U64), U64 -> U64
count_rows = |pz, rows_of, grid, colsum, found| {
    n = pz.side
    r = List.len(grid) / n
    if found >= 2 {
        found
    } else if r == n {
        if colsum == pz.col_clues { found + 1 } else { found }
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

## Places up to `left` shutters on free rooms with no shutter beside them, 400 draws at most.
place : U64, Placed, U64, U64 -> Placed
place = |n, acc, left, tries|
    if left == 0 or tries == 0 {
        acc
    } else {
        d = Rng.park_miller_sample(acc.rng, n * n)
        crowded = (List.get(acc.grid, d.index) ?? 0) == 1 or shut_beside(n, acc.grid, d.index) > 0
        if crowded {
            place(n, { rng: d.rng, grid: acc.grid }, left, tries - 1)
        } else {
            place(n, { rng: d.rng, grid: List.set(acc.grid, d.index, 1) ?? acc.grid }, left - 1, tries - 1)
        }
    }

## Moves tenants into random open, lit rooms until the solution is unique.
move_in : Puzzle, List(U64), U64, U64 -> Puzzle
move_in = |pz, truth, rng, tries|
    if tries == 0 or solutions(pz) == 1 {
        pz
    } else {
        n = pz.side
        d = Rng.park_miller_sample(rng, n * n)
        light = daylight(n, truth, d.index)
        taken = (List.get(truth, d.index) ?? 0) == 1 or (List.get(pz.tenants, d.index) ?? 0) != 0 or light == 0
        if taken {
            move_in(pz, truth, d.rng, tries - 1)
        } else {
            moved = List.set(pz.tenants, d.index, light) ?? pz.tenants
            move_in({ ..pz, tenants: moved }, truth, d.rng, tries - 1)
        }
    }

## The fixed tutorial: one shutter in every row and three tenants.
tutorial_truth : List(U64)
tutorial_truth = List.map(RocList.indices(25), |i| if i == 0 or i == 7 or i == 14 or i == 18 or i == 24 { 1 } else { 0 })

Dealt : { truth : List(U64), puzzle : Puzzle }

deal : U64, U64 -> Dealt
deal = |seed, difficulty| {
    n = side_of(difficulty)
    if difficulty == 1 {
        truth = tutorial_truth
        clues = clues_of(n, truth)
        tenants = List.map(RocList.indices(n * n), |i| if i == 8 or i == 12 or i == 20 { daylight(n, truth, i) } else { 0 })
        { truth, puzzle: { side: n, row_clues: clues.rows, col_clues: clues.cols, tenants } }
    } else {
        placed = place(n, { rng: seed + 1, grid: List.repeat(0, n * n) }, shutters_of(difficulty), 400)
        clues = clues_of(n, placed.grid)
        bare = { side: n, row_clues: clues.rows, col_clues: clues.cols, tenants: List.repeat(0, n * n) }
        { truth: placed.grid, puzzle: move_in(bare, placed.grid, placed.rng, 400) }
    }
}

## `legacy` facades come from WT1 saves: they replay under the old rules
## (no strikes, no hint cap) and save back as WT1. Reset, next and the
## level key all deal a fresh facade under the current rules.
start_mode : U64, U64, Bool -> Model
start_mode = |seed, difficulty, legacy| {
    s = seed % seed_count
    dealt = deal(s, difficulty)
    pz = dealt.puzzle
    {
        seed: s, difficulty, side: pz.side, truth: dealt.truth, tenants: pz.tenants,
        row_clues: pz.row_clues, col_clues: pz.col_clues, board: List.repeat(0, pz.side * pz.side),
        cx: 0, cy: 0, marks: 0, phase: "in_progress", path: "",
        strikes: 0, hints: 0, show_help: Bool.False, legacy, last: "",
    }
}

start : U64, U64 -> Model
start = |seed, difficulty| start_mode(seed, difficulty, Bool.False)

start_legacy : U64, U64 -> Model
start_legacy = |seed, difficulty| start_mode(seed, difficulty, Bool.True)

init : U64 -> Model
init = |seed| start(seed, 2)

puzzle_of : Model -> Puzzle
puzzle_of = |m| { side: m.side, row_clues: m.row_clues, col_clues: m.col_clues, tenants: m.tenants }

## ---- rules -----------------------------------------------------------------------

level_name : Model -> Str
level_name = |m| if m.difficulty == 1 { "Tutorial" } else if m.difficulty == 2 { "Normal" } else { "Hard" }

shut : Model -> List(U64)
shut = |m| List.map(m.board, |v| if v == 1 { 1 } else { 0 })

row_over : Model -> List(Bool)
row_over = |m| {
    clues = clues_of(m.side, shut(m))
    List.map_with_index(clues.rows, |k, r| k > (List.get(m.row_clues, r) ?? 0))
}

col_over : Model -> List(Bool)
col_over = |m| {
    clues = clues_of(m.side, shut(m))
    List.map_with_index(clues.cols, |k, c| k > (List.get(m.col_clues, c) ?? 0))
}

sharing : Model -> Bool
sharing = |m| {
    s = shut(m)
    List.any(RocList.indices(m.side * m.side), |i| (List.get(s, i) ?? 0) == 1 and shut_beside(m.side, s, i) > 0)
}

## A tenant left with fewer clear diagonals than it shows.
too_dark : Model, U64 -> Bool
too_dark = |m, i| {
    want = List.get(m.tenants, i) ?? 0
    want != 0 and daylight(m.side, shut(m), i) < want
}

any_over : Model -> Bool
any_over = |m| List.any(row_over(m), |b| b) or List.any(col_over(m), |b| b) or List.any(RocList.indices(m.side * m.side), |i| too_dark(m, i))

shutters : Model -> U64
shutters = |m| total(m.truth)

tenant_count : Model -> U64
tenant_count = |m| List.count_if(m.tenants, |t| t != 0)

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
        { ..m, cx, cy, path: "${m.path}${key}", last: "" }
    }
}

## X shutters or opens a room; Z puts or clears a dot. Tenants' rooms stay
## open. Shuttering a room that should stay lit is a strike (opening it
## again does not erase the strike); the third strike loses the facade.
mark : Model, Str -> Model
mark = |m, key| {
    i = m.cy * m.side + m.cx
    if (List.get(m.tenants, i) ?? 0) != 0 {
        m
    } else {
        now = List.get(m.board, i) ?? 0
        next_value = if key == "x" { if now == 1 { 0 } else { 1 } } else if now == 2 { 0 } else { 2 }
        board = List.set(m.board, i, next_value) ?? m.board
        counted = if key == "x" { m.marks + 1 } else { m.marks }
        wrong = key == "x" and next_value == 1 and (List.get(m.truth, i) ?? 0) != 1
        strikes = if wrong and !m.legacy { m.strikes + 1 } else { m.strikes }
        last =
            if key == "z" { if next_value == 2 { "dot" } else { "undot" } }
            else if next_value == 0 { "open" }
            else if wrong { "bad" }
            else { "good" }
        marked = { ..m, board, marks: counted, strikes, last, path: "${m.path}${key}" }
        if shut(marked) == m.truth { { ..marked, phase: "won" } }
        else if strikes >= max_strikes { { ..marked, phase: "lost" } }
        else { marked }
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)

## H shutters one true room for you, at a cost of three presses of par
## and one of at most three hints a facade (legacy facades keep the old
## unlimited hint). A spent hint key is a no-op, so it never enters a tape.
hint_mark : Model -> Model
hint_mark = |m|
    if !m.legacy and m.hints >= max_hints {
        m
    } else {
        match List.find_first(RocList.indices(m.side * m.side), |i| (List.get(m.truth, i) ?? 0) == 1 and (List.get(m.board, i) ?? 0) != 1) {
            Ok(i) => {
                board = List.set(m.board, i, 1) ?? m.board
                hints = if m.legacy { m.hints } else { m.hints + 1 }
                marked = { ..m, board, marks: m.marks + 3, hints, last: "hint", cx: i % m.side, cy: i / m.side, path: "${m.path}h" }
                if shut(marked) == m.truth { { ..marked, phase: "won" } } else { marked }
            }
            Err(_) => m
        }
    }

## Every alias folds to one canonical tape key before dispatch: arrows,
## capitals, words and the declared button labels all reach the same
## transition, and the tape only ever stores the canonical key. Note the
## down button is [Down s]: a bare "v" stays the level key it has always
## been on a tape, so old saves replay unchanged.
canonical_key : Str -> Str
canonical_key = |key|
    if key == "up" or key == "Up" or key == "ArrowUp" or key == "^" or key == "[^ w]" or key == "W" { "w" }
    else if key == "down" or key == "Down" or key == "ArrowDown" or key == "[Down s]" or key == "S" { "s" }
    else if key == "left" or key == "Left" or key == "ArrowLeft" or key == "<" or key == "[< a]" or key == "A" { "a" }
    else if key == "right" or key == "Right" or key == "ArrowRight" or key == ">" or key == "[> d]" or key == "D" { "d" }
    else if key == "X" or key == "shutter" or key == "Shutter" or key == "[Shutter x]" { "x" }
    else if key == "Z" or key == "dot" or key == "Dot" or key == "[Dot z]" { "z" }
    else if key == "H" or key == "hint" or key == "Hint" or key == "[Hint]" or key == "[Hint h]" { "h" }
    else if key == "V" or key == "level" or key == "Level" or key == "[Level v]" { "v" }
    else if key == "help" or key == "Help" or key == "[Help]" or key == "[Help ?]" { "?" }
    else if key == "N" or key == "Next" or key == "[Next]" or key == "[Next next]" { "next" }
    else if key == "Reset" or key == "restart" or key == "[Reset]" or key == "[Reset reset]" { "reset" }
    else { key }

## A solve escalates: Tutorial to Normal to Hard, then Hard again on a
## fresh seed. A loss retries the same level on a fresh seed.
next_facade : Model -> Model
next_facade = |m|
    if m.phase == "won" and m.difficulty < 3 {
        start(m.seed + 1, m.difficulty + 1)
    } else {
        start(m.seed + 1, m.difficulty)
    }

## Help toggles alone do not count as play, so the level key still works
## after reading the help.
only_help : Str -> Bool
only_help = |path| List.all(Str.to_utf8(path), |b| b == 63)

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = canonical_key(raw)
    if key == "reset" { start(m.seed, m.difficulty) }
    else if key == "next" and m.phase != "in_progress" { next_facade(m) }
    else if key == "?" and Str.count_utf8_bytes(m.path) < max_path {
        { ..m, show_help: !m.show_help, path: "${m.path}?" }
    }
    else if m.phase != "in_progress" { m }
    else if key == "v" and only_help(m.path) {
        { ..start(m.seed, 1 + m.difficulty % 3), show_help: m.show_help, path: m.path }
    }
    else if key == "w" or key == "a" or key == "s" or key == "d" { capped(step(m, key)) }
    else if key == "x" or key == "z" { capped(mark(m, key)) }
    else if key == "h" { capped(hint_mark(m)) }
    else { m }
}

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

## Rows and columns whose shutter count already matches the clue.
satisfied : Model -> U64
satisfied = |m| {
    clues = clues_of(m.side, shut(m))
    List.count_if(RocList.indices(m.side), |r| (List.get(clues.rows, r) ?? 0) == (List.get(m.row_clues, r) ?? 0))
    + List.count_if(RocList.indices(m.side), |c| (List.get(clues.cols, c) ?? 0) == (List.get(m.col_clues, c) ?? 0))
}

## Live: 25 a satisfied row or column, less 50 a strike and 25 a hint,
## floored at zero. A solve pays 500, plus 25 for every shutter press
## under twice the shutter count (par; hints cost three presses), less
## 75 a strike and 50 a hint, floored at 250. A clean solve scores
## exactly what it always did.
points : Model -> U64
points = |m| {
    par = 2 * shutters(m)
    if m.phase == "won" {
        base = if m.marks >= par { 500 } else { 500 + 25 * (par - m.marks) }
        penalty = 75 * m.strikes + 50 * m.hints
        net = if base > penalty { base - penalty } else { 0 }
        if net < 250 { 250 } else { net }
    } else {
        base = 25 * satisfied(m)
        penalty = 50 * m.strikes + 25 * m.hints
        if base > penalty { base - penalty } else { 0 }
    }
}

## Grade rank 5 (S) to 1 (D) for a solve, 0 (F) for a loss. Read live it
## is the best grade still attainable at the current presses, strikes
## and hints, so the goal line can show the pace. S needs perfect
## presses with no strikes or hints; A finishes by par with at most one
## of each; B by three presses a shutter with at most two of each; C by
## four presses a shutter; any slower solve is D.
grade_rank : Model -> U64
grade_rank = |m| {
    n = shutters(m)
    if m.phase == "lost" { 0 }
    else if m.marks <= n and m.strikes == 0 and m.hints == 0 { 5 }
    else if m.marks <= 2 * n and m.strikes <= 1 and m.hints <= 1 { 4 }
    else if m.marks <= 3 * n and m.strikes <= 2 and m.hints <= 2 { 3 }
    else if m.marks <= 4 * n { 2 }
    else { 1 }
}

grade_name : U64 -> Str
grade_name = |rank|
    match rank {
        5 => "S"
        4 => "A"
        3 => "B"
        2 => "C"
        1 => "D"
        _ => "F"
    }

grade : Model -> Str
grade = |m| grade_name(grade_rank(m))

## ---- view ----------------------------------------------------------------------

cell_text : Model, U64, U64 -> Str
cell_text = |m, r, c| {
    i = r * m.side + c
    t = List.get(m.tenants, i) ?? 0
    v = List.get(m.board, i) ?? 0
    glyph = if t != 0 { t.to_str() } else if v == 1 { "#" } else if v == 2 { "-" } else { "." }
    if c == m.cx and r == m.cy { "[${glyph}]" }
    else if t != 0 and too_dark(m, i) { "(${glyph}!" }
    else if t != 0 { "(${glyph})" }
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
    grade_text = grade(m)
    strikes_text = m.strikes.to_str()
    max_strikes_text = max_strikes.to_str()
    hints_text = m.hints.to_str()
    max_hints_text = max_hints.to_str()
    if m.phase == "won" { "Assessed! Grade ${grade_text}. Every tenant keeps the sky." }
    else if m.phase == "lost" and m.strikes >= max_strikes { "Assessor closes the facade: ${strikes_text} strikes. Grade F. Next for a fresh facade, Reset to retry." }
    else if m.phase == "lost" { "Out of moves. Grade F. Next for a fresh facade, Reset to retry." }
    else if sharing(m) { "Two shutters share a wall. They never do." }
    else if any_over(m) { "DANGER: too many shutters, or a tenant in the dark, where ! shows." }
    else if m.last == "bad" { "Wrong room: that one stays lit. Strike ${strikes_text} of ${max_strikes_text}; X opens it again." }
    else if m.last == "good" { "That shutter belongs there. Keep going." }
    else if m.last == "hint" { "Hint shuttered a true room (${hints_text} of ${max_hints_text} hints used)." }
    else if m.last == "open" { "Room opened again. The strike, if any, stays on the ledger." }
    else if m.last == "dot" { "Dot noted: this room stays open. Dots are free notes." }
    else if m.path == "" { "Shutter rooms to match the row and column counts. Keep the tenants' diagonals clear." }
    else if (List.get(m.tenants, i) ?? 0) != 0 { "A tenant: open room, and its number counts the diagonals that reach the sky." }
    else { "A shutter blocks every diagonal that runs through it." }
}

## The danger line names the nearest way to lose, or stays empty.
danger : Model -> Str
danger = |m| {
    closed = total(shut(m))
    if m.phase != "in_progress" { "" }
    else if !m.legacy and m.strikes + 1 == max_strikes {
        "DANGER: one more wrong shutter and the assessor closes the facade!"
    } else if closed >= shutters(m) {
        "DANGER: every shutter is placed but the facade is wrong; open a wrong room."
    } else if !m.legacy and m.hints >= max_hints {
        "DANGER: hints spent; the rest of the facade is on you."
    } else { "" }
}

goal_line : Model -> Str
goal_line = |m| {
    n_text = shutters(m).to_str()
    par_text = (2 * shutters(m)).to_str()
    pace_text = grade(m)
    strikes_text = m.strikes.to_str()
    max_strikes_text = max_strikes.to_str()
    hints_text = m.hints.to_str()
    max_hints_text = max_hints.to_str()
    if m.legacy {
        "Goal: shutter ${n_text} rooms, par ${par_text} presses (legacy facade: no strikes)"
    } else {
        "Goal: shutter ${n_text} rooms by par ${par_text} presses | Pace ${pace_text} | Strikes ${strikes_text}/${max_strikes_text} Hints ${hints_text}/${max_hints_text}"
    }
}

help_lines : List(Str)
help_lines = [
    "Help: match the row and column clues; no two shutters share a wall.",
    "A tenant's number counts its diagonals that reach the sky; keep one clear.",
    "Wrong shutter = strike, 3 strikes lose. Hint shutters a true room:",
    "+3 presses, 3 hints a facade. Grade S perfect, A by par, then B/C/D;",
    "strikes and hints cap the grade. Dots are free notes. V picks the level",
    "before play; Next after a solve deals a harder facade.",
]

view : Model -> Str
view = |m| {
    closed = total(shut(m))
    level_text = level_name(m)
    pts_text = points(m).to_str()
    grade_text = grade(m)
    grade_tag = if m.phase == "in_progress" { "Pace" } else { "Grade" }
    closed_text = closed.to_str()
    shutters_text = shutters(m).to_str()
    marks_text = m.marks.to_str()
    par_text = (2 * shutters(m)).to_str()
    lines_text = satisfied(m).to_str()
    lines_total_text = (2 * m.side).to_str()
    strikes_text = m.strikes.to_str()
    max_strikes_text = max_strikes.to_str()
    hints_text = m.hints.to_str()
    max_hints_text = max_hints.to_str()
    footer =
        if m.phase == "won" { "Next: harder facade  Reset: retry  ? help" }
        else if m.phase == "lost" { "Next: fresh facade  Reset: retry same  ? help" }
        else if m.path == "" { "WASD/arrows move  X shutter  Z dot  H hint  V level before play  ? help" }
        else { "WASD/arrows move  X shutter  Z dot  H hint  ? help" }
    base = [
        "WINDOW TAX  ${level_text}  ${pts_text} pts  ${grade_tag} ${grade_text}",
        grid_text(m),
        "Shutters ${closed_text} of ${shutters_text}  Presses ${marks_text}/${par_text}  Lines right ${lines_text}/${lines_total_text}  Strikes ${strikes_text}/${max_strikes_text}  Hints ${hints_text}/${max_hints_text}",
        goal_line(m),
        notice(m),
    ]
    danger_text = danger(m)
    with_danger = if danger_text == "" { base } else { List.append(base, danger_text) }
    with_help = if m.show_help { List.concat(with_danger, help_lines) } else { with_danger }
    buttons = [
        "[^ w] [< a] [Down s] [> d] [Shutter x] [Dot z]",
        "[Hint h] [Level v] [Help ?] [Next next] [Reset reset]",
        footer,
    ]
    Str.join_with(List.concat(with_help, buttons), "\n")
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Record.completion({
    app_id: "window-tax", title: "Window Tax", phase: m.phase, level: level_name(m), difficulty: m.difficulty, score: points(m),
    fields: [
        { name: "marks", value: m.marks }, { name: "shutters", value: shutters(m) }, { name: "tenants", value: tenant_count(m) },
        { name: "strikes", value: m.strikes }, { name: "hints", value: m.hints }, { name: "grade_rank", value: grade_rank(m) },
    ],
})

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# The header holds the seed and the level; the tape holds every accepted
# input, so restore deals the same facade and replays every mark. Strikes,
# hints, help and the last-action feedback are all derived from the tape,
# so WT2 needs no extra fields. WT1 saves still restore: they replay
# under the old rules (no strikes, unlimited hints) and save back as WT1,
# so a pre-ledger tape with three wrong shutters is not lost on load.
snapshot : Model -> Str
snapshot = |m| {
    tag = if m.legacy { "WT1" } else { "WT2" }
    Tape.write(tag, m.seed, m.difficulty, m.path)
}

restore : Str -> Model
restore = |text| {
    limits = { seeds: seed_count, levels: 3, budget: max_path }
    replay_step = |m, key| update(m, 1, key)
    match Tape.replay(text, "WT2", limits, start, replay_step, snapshot) {
        Ok(m) => m
        Err(_) => Tape.replay(text, "WT1", limits, start_legacy, replay_step, snapshot) ?? init(0)
    }
}

## ---- tests -------------------------------------------------------------------

set_cells : List(U64) -> List(U64)
set_cells = |cells| List.keep_if(RocList.indices(List.len(cells)), |i| (List.get(cells, i) ?? 0) != 0)

## Seed 0 on Normal, one press per shutter.
route_zero : Str
route_zero = "ddxdddxsaaaaxdddxsaaaaxsddddxssaaaaxddx"

## The tutorial, reached with V twice before play.
route_tutorial : Str
route_tutorial = "vvxsddxsddxsaxsdx"

# The tutorial has exactly one solution, and moving any tenant out breaks that.
expect {
    tut = puzzle_of(start(0, 1))
    solutions(tut) == 1 and List.all([8, 12, 20], |i| solutions({ ..tut, tenants: List.set(tut.tenants, i, 0) ?? [] }) == 2)
}
expect {
    tut = start(0, 1)
    tut.row_clues == [1, 1, 1, 1, 1] and tut.col_clues == [1, 0, 1, 1, 2] and set_cells(tut.tenants) == [8, 12, 20] and List.get(tut.tenants, 8) == Ok(3) and List.get(tut.tenants, 12) == Ok(2) and List.get(tut.tenants, 20) == Ok(4)
}
expect deal(0, 1) == deal(37, 1)
expect List.len(patterns(5)) == 13 and List.len(patterns(6)) == 21 and List.len(patterns(7)) == 34
expect walls(5, 0) == [5, 1] and List.len(walls(5, 12)) == 4 and List.len(walls(6, 11)) == 3
expect daylight(5, tutorial_truth, 8) == 3 and daylight(5, List.repeat(0, 25), 0) == 4 and daylight(5, List.repeat(0, 25), 12) == 4
expect {
    m = init(0)
    set_cells(m.truth) == [2, 5, 7, 10, 12, 22, 30, 32] and set_cells(m.tenants) == [3, 11, 14, 19, 34] and m.row_clues == [2, 2, 1, 1, 0, 2] and m.col_clues == [2, 1, 2, 0, 2, 1]
}
expect List.get(init(0).tenants, 3) == Ok(3) and List.get(init(0).tenants, 11) == Ok(4) and total(init(0).tenants) == 17
expect {
    m = start(0, 3)
    set_cells(m.truth) == [3, 5, 7, 9, 11, 13, 15, 17, 32, 41, 47] and tenant_count(m) == 12 and total(m.tenants) == 39
}
expect {
    m = init(5)
    set_cells(m.truth) == [5, 10, 14, 18, 25, 27, 32, 35] and set_cells(m.tenants) == [6, 8, 13, 16, 24, 30]
}
expect set_cells(init(1).truth) == [2, 6, 9, 11, 14, 25, 28, 30] and set_cells(start(1, 3).truth) == [8, 11, 13, 17, 22, 25, 34, 35, 37, 40, 46]
expect solutions(puzzle_of(init(0))) == 1 and solutions(puzzle_of(init(7))) == 1 and solutions(puzzle_of(start(4, 3))) == 1 and solutions(puzzle_of(start(10, 3))) == 1
expect tenant_count(init(7)) == 6 and tenant_count(start(4, 3)) == 7 and tenant_count(start(10, 3)) == 10
expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.marks == 8 and points(out) == 700 and restore(snapshot(out)) == out
}
expect {
    out = play(init(0), route_tutorial)
    out.phase == "won" and out.difficulty == 1 and out.marks == 5 and points(out) == 625 and restore(snapshot(out)) == out
}
expect {
    two = play(init(0), "xddx")
    sharing(two) == Bool.False and sharing(play(init(0), "xsx")) and Str.contains(view(play(init(0), "xdx")), "Two shutters share a wall.")
}
expect {
    m = play(init(0), "xddxddx")
    row_over(m) == [Bool.True, Bool.False, Bool.False, Bool.False, Bool.False, Bool.False] and Str.contains(view(m), "  2 !\n")
}
expect {
    one = play(init(0), "sddx")
    too_dark(one, 3) == Bool.False and too_dark(play(one, "ddx"), 3) and Str.contains(view(play(one, "ddx")), "(3!")
}
expect play(init(0), "zz").board == init(0).board and play(init(0), "zz").marks == 0 and List.get(play(init(0), "z").board, 0) == Ok(2) and List.get(play(init(0), "zx").board, 0) == Ok(1)
expect play(init(0), "xx").board == init(0).board and play(init(0), "xx").marks == 2
expect play(init(0), "dddddddd").cx == 5 and play(init(0), "wa").path == "" and play(init(0), "dddx").path == "ddd"
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and harder.side == 7 and List.len(harder.board) == 49 and play(harder, "dv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect Str.contains(view(init(0)), "[.] .  . (3) .  .   2\n .  .  .  .  . (4)  2\n")
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "x") == play(init(0), route_zero)
expect update(play(init(0), "vvx"), 1, "reset") == start(0, 1)
expect init(95) == init(5) and restore(snapshot(play(init(5), "vxdz"))) == play(init(5), "vxdz")
expect {
    snap = snapshot(play(init(0), "x"))
    restore("${snap}q") == init(0)
}
expect restore("WT1104") == init(0) and restore("WT1002") == init(0) and restore("WT1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"p1\":700") and Str.contains(view(play(init(0), route_zero)), "Assessed!")
# Buttons/arrows, hint cost, next facade, live line score.
expect update(init(0), 1, "right").path == "d" and update(init(0), 1, "down").path == "s"
expect {
    hinted = play(init(0), "h")
    total(shut(hinted)) == 1 and hinted.marks == 3 and restore(snapshot(hinted)) == hinted
}
expect {
    won = play(init(0), route_zero)
    nxt = update(won, 1, "next")
    nxt.seed == 1 and nxt.phase == "in_progress" and update(init(0), 1, "next") == init(0)
}
expect points(init(0)) > 0 and satisfied(play(init(0), route_zero)) == 12

# --- Assessor's ledger: strikes, hints, grade, escalation, buttons ---

# Three wrong shutters lose the facade; next deals fresh at the same
# level, reset retries the same seed, and the loss snapshots/restores.
expect {
    lost = play(init(0), "xxxxx")
    lost.phase == "lost" and lost.strikes == 3 and lost.marks == 5 and grade(lost) == "F"
        and Str.contains(view(lost), "Grade F") and update(lost, 1, "x") == lost
        and update(lost, 1, "next").seed == 1 and update(lost, 1, "next").difficulty == 2
        and update(lost, 1, "reset") == init(0) and restore(snapshot(lost)) == lost
}

# Two strikes is DANGER; wrong and right shutters both get feedback, and
# live points are docked for strikes.
expect {
    dangered = play(init(0), "xddddx")
    dangered.strikes == 2 and Str.contains(view(dangered), "DANGER: one more wrong shutter")
        and Str.contains(view(play(init(0), "x")), "Strike 1 of 3")
        and Str.contains(view(play(init(0), "ddx")), "That shutter belongs")
        and points(dangered) == 0
}

# Hints cap at three a facade; a fourth hint key is a no-op.
expect {
    hinted = play(init(0), "hhh")
    hinted.hints == 3 and hinted.marks == 9 and total(shut(hinted)) == 3
        and play(hinted, "h") == hinted and Str.contains(view(hinted), "hints spent")
        and restore(snapshot(hinted)) == hinted
}

# A perfect solve grades S at the old score; one hint or one strike caps
# the same solve at A and docks the points.
expect {
    perfect = play(init(0), route_zero)
    hinted_win = play(init(0), "vvhsddxsddxsaxsdx")
    struck_win = play(init(0), "xxddxdddxsaaaaxdddxsaaaaxsddddxssaaaaxddx")
    grade(perfect) == "S" and points(perfect) == 700
        and hinted_win.phase == "won" and hinted_win.hints == 1 and hinted_win.marks == 7
        and grade(hinted_win) == "A" and points(hinted_win) == 525
        and struck_win.phase == "won" and struck_win.strikes == 1 and struck_win.marks == 10
        and grade(struck_win) == "A" and points(struck_win) == 575
        and restore(snapshot(hinted_win)) == hinted_win
}

# Grade thresholds by presses, with strikes and hints capping the grade.
expect grade({ ..init(0), phase: "won", marks: 16 }) == "A"
    and grade({ ..init(0), phase: "won", marks: 17 }) == "B"
    and grade({ ..init(0), phase: "won", marks: 25 }) == "C"
    and grade({ ..init(0), phase: "won", marks: 33 }) == "D"
    and grade({ ..init(0), phase: "lost", marks: 8 }) == "F"
    and grade({ ..init(0), phase: "won", marks: 8, hints: 1 }) == "A"
    and grade({ ..init(0), phase: "won", marks: 8, strikes: 2 }) == "B"

# Next after a solve escalates Tutorial to Normal to Hard, then stays
# Hard on a fresh seed; next mid-facade is a no-op.
expect {
    tut_won = play(init(0), route_tutorial)
    normal_won = play(init(0), route_zero)
    hard_next = update({ ..start(0, 3), phase: "won" }, 1, "next")
    update(tut_won, 1, "next").difficulty == 2
        and update(normal_won, 1, "next").difficulty == 3
        and update(normal_won, 1, "next").seed == 1
        and hard_next.difficulty == 3 and hard_next.seed == 1
        and update(init(0), 1, "next") == init(0)
}

# The declared button row, words and capitals all fold to the canonical
# tape keys; a bare "v" is still the level key, never move-down.
expect Str.contains(view(init(0)), "[Down s]")
    and Str.contains(view(init(0)), "[Next next]")
    and Str.contains(view(init(0)), "[Reset reset]")
    and update(init(0), 1, "[Down s]") == play(init(0), "s")
    and update(init(0), 1, "Down") == play(init(0), "s")
    and update(init(0), 1, "S") == play(init(0), "s")
    and update(init(0), 1, "[Hint h]") == play(init(0), "h")
    and update(init(0), 1, "Hint") == play(init(0), "h")
    and update(init(0), 1, "X") == play(init(0), "x")
    and update(init(0), 1, "v").difficulty == 3 and update(init(0), 1, "v").cy == 0

# Help toggles on the tape and snapshots; the goal line names par and pace.
expect {
    helped = play(init(0), "?")
    helped.show_help and Str.contains(view(helped), "3 strikes lose")
        and play(helped, "?").show_help == Bool.False
        and restore(snapshot(helped)) == helped
        and Str.contains(view(init(0)), "Goal: shutter 8 rooms by par 16 presses")
        and Str.contains(view(init(0)), "Pace S")
        and play(init(0), "?v").difficulty == 3 and play(init(0), "?v").show_help
        and restore(snapshot(play(init(0), "?v"))) == play(init(0), "?v")
}

# WT2 is the current save; a WT1 tape with three wrong shutters still
# restores under the old rules and saves back byte-identical, while the
# same tape loses under the ledger. Reset migrates a legacy facade.
expect {
    legacy = restore("WT1102xxxxxx")
    Str.starts_with(snapshot(init(0)), "WT2")
        and legacy.legacy and legacy.phase == "in_progress" and legacy.strikes == 0 and legacy.marks == 6
        and snapshot(legacy) == "WT1102xxxxxx"
        and play(init(0), "xxxxxx").phase == "lost"
        and update(legacy, 1, "reset") == init(0)
}

# Legacy hints stay unlimited, exactly as the WT1 tape recorded them.
expect {
    legacy_hinted = restore("WT1102hhhh")
    legacy_hinted.legacy and total(shut(legacy_hinted)) == 4 and legacy_hinted.marks == 12
        and snapshot(legacy_hinted) == "WT1102hhhh"
}

# Records carry the ledger: strikes, hints and the grade rank.
expect Str.contains(records(play(init(0), "xddddx")), "\"strikes\":2")
    and Str.contains(records(play(init(0), "xddddx")), "\"hints\":0")
    and Str.contains(records(play(init(0), route_zero)), "\"grade_rank\":5")

# Every shutter placed on a wrong facade is its own danger.
expect Str.contains(
    danger({ ..init(0), board: [1, 0, 1, 0, 1, 1, 0, 1, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] }),
    "every shutter is placed",
)

# Dots stay free notes, and a shutter press replaces a dot.
expect {
    dotted = play(init(0), "z")
    dotted.marks == 0 and dotted.strikes == 0 and Str.contains(view(dotted), "Dots are free")
        and List.get(play(init(0), "ddzx").board, 2) == Ok(1)
}

# The live pace drops as strikes land: clean S, one strike A, two B.
expect grade(init(0)) == "S" and grade(play(init(0), "x")) == "A" and grade(play(init(0), "xddddx")) == "B"
