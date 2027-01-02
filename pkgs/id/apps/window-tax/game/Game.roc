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
import kit.Tape
import rng.Rng
import lib.RocList
import primitives.Cohort

Model : {
    seed : U64, difficulty : U64, side : U64, truth : List(U64), tenants : List(U64),
    row_clues : List(U64), col_clues : List(U64), board : List(U64),
    cx : U64, cy : U64, marks : U64, phase : Str, path : Str,
    banked : U64, banked_level : U64, hints : U64, resets : U64,
    home_seed : U64, home_difficulty : U64, msg : Str,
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

## A fresh facade inside a session: `path` is the whole session tape so
## far (transitions included) and home_* is the facade the tape started
## on, so a snapshot replays the session and re-derives banked points,
## hints and resets from play that actually happened.
fresh : U64, U64, U64, Str, U64, U64 -> Model
fresh = |seed, difficulty, banked, path, home_seed, home_difficulty| {
    s = seed % seed_count
    dealt = deal(s, difficulty)
    pz = dealt.puzzle
    {
        seed: s, difficulty, side: pz.side, truth: dealt.truth, tenants: pz.tenants,
        row_clues: pz.row_clues, col_clues: pz.col_clues, board: List.repeat(0, pz.side * pz.side),
        cx: 0, cy: 0, marks: 0, phase: "in_progress", path,
        banked, banked_level: 1, hints: 0, resets: 0, home_seed, home_difficulty, msg: "",
    }
}

start : U64, U64 -> Model
start = |seed, difficulty| fresh(seed, difficulty, 0, "", seed % seed_count, difficulty)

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

## Shutter presses (a hint counts three) the assessor allows before the
## facade is closed: three times the shutter count, so par (twice the
## shutter count, where the speed bonus runs out) leaves a third in hand.
press_budget : Model -> U64
press_budget = |m| 3 * shutters(m)

## At most three hints a facade, however often it is reset: a hint can
## point the way, never shutter the whole facade for you.
hint_cap : U64
hint_cap = 3

## ---- play ----------------------------------------------------------------------

step : Model, Str -> Model
step = |m, key| {
    n = m.side
    room = if key == "w" { m.cy > 0 } else if key == "s" { m.cy < n - 1 } else if key == "a" { m.cx > 0 } else { m.cx < n - 1 }
    if !room {
        { ..m, msg: "NOTICE: the facade ends there; the cursor stays put." }
    } else {
        cx = if key == "a" { m.cx - 1 } else if key == "d" { m.cx + 1 } else { m.cx }
        cy = if key == "w" { m.cy - 1 } else if key == "s" { m.cy + 1 } else { m.cy }
        { ..m, cx, cy, msg: "", path: "${m.path}${key}" }
    }
}

## X shutters or opens a room; Z puts or clears a dot. Tenants' rooms stay open.
mark : Model, Str -> Model
mark = |m, key| {
    i = m.cy * m.side + m.cx
    if (List.get(m.tenants, i) ?? 0) != 0 {
        { ..m, msg: "NOTICE: a tenant lives there; that room stays open." }
    } else {
        now = List.get(m.board, i) ?? 0
        next_value = if key == "x" { if now == 1 { 0 } else { 1 } } else if now == 2 { 0 } else { 2 }
        board = List.set(m.board, i, next_value) ?? m.board
        counted = if key == "x" { m.marks + 1 } else { m.marks }
        marked = { ..m, board, marks: counted, msg: "", path: "${m.path}${key}" }
        if shut(marked) == m.truth { { ..marked, phase: "won" } } else { marked }
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)

## H helps at a cost of three presses: it first opens a wrongly shuttered
## room, otherwise it shutters one true room for you. Either way the board
## moves one room closer, so a hint is never a dead press in progress.
hint_at : Model, U64, U64 -> Model
hint_at = |m, i, value| {
    board = List.set(m.board, i, value) ?? m.board
    marked = { ..m, board, marks: m.marks + 3, hints: m.hints + 1, cx: i % m.side, cy: i / m.side, msg: "", path: "${m.path}h" }
    if shut(marked) == m.truth { { ..marked, phase: "won" } } else { marked }
}

hint_mark : Model, Bool -> Model
hint_mark = |m, enforce| if enforce and m.hints >= hint_cap {
    { ..m, msg: "NOTICE: no hints left on this facade; the assessor has helped enough." }
} else match List.find_first(RocList.indices(m.side * m.side), |i| (List.get(m.truth, i) ?? 0) == 0 and (List.get(m.board, i) ?? 0) == 1) {
    Ok(i) => hint_at(m, i, 0)
    Err(_) => match List.find_first(RocList.indices(m.side * m.side), |i| (List.get(m.truth, i) ?? 0) == 1 and (List.get(m.board, i) ?? 0) != 1) {
        Ok(i) => hint_at(m, i, 1)
        Err(_) => m
    }
}

## Spending past the press budget without solving closes the facade.
## A winning press counts even when it spends the last of the budget.
## The closure is for crossing the budget in live play: a model a
## legacy tape restored already past the budget is not closed by its
## next press — it can be finished, banking nothing per clean_win.
after_press : U64, Model, Bool -> Model
after_press = |before_marks, m, enforce| if enforce and m.phase == "in_progress" and m.marks > press_budget(m) and before_marks <= press_budget(m) { { ..m, phase: "lost" } } else { m }

## Every surface speaks the same commands: the declared button labels, the
## words a text or terminal player types, capitals, arrows and WASD all land
## on the one canonical key the tape records.
canonical : Str -> Str
canonical = |key|
    if key == "w" or key == "W" or key == "up" or key == "Up" or key == "UP" or key == "^" { "w" }
    else if key == "s" or key == "S" or key == "down" or key == "Down" or key == "DOWN" { "s" }
    else if key == "a" or key == "A" or key == "left" or key == "Left" or key == "LEFT" or key == "<" { "a" }
    else if key == "d" or key == "D" or key == "right" or key == "Right" or key == "RIGHT" or key == ">" { "d" }
    else if key == "x" or key == "X" or key == "shutter" or key == "Shutter" or key == "X shutter" or key == "toggle" { "x" }
    else if key == "z" or key == "Z" or key == "dot" or key == "Dot" or key == "Z dot" { "z" }
    else if key == "h" or key == "H" or key == "hint" or key == "Hint" or key == "H hint" { "h" }
    else if key == "v" or key == "V" or key == "level" or key == "Level" { "v" }
    else if key == "reset" or key == "Reset" or key == "RESET" or key == "restart" or key == "Restart" or key == "r" or key == "R" { "reset" }
    else if key == "next" or key == "Next" or key == "NEXT" or key == "n" or key == "N" { "next" }
    else { key }

## A win inside the press budget is the only win that banks or escalates:
## a legacy tape restored past the budget can be finished, but for no
## points and no promotion.
clean_win : Model -> Bool
clean_win = |m| m.phase == "won" and m.marks <= press_budget(m)

reset_live : Model -> Bool
reset_live = |m| m.phase != "in_progress" or m.cx != 0 or m.cy != 0 or List.any(m.board, |v| v != 0)

## Reset clears the board but never refunds presses or hints, so a
## revealed answer cannot be replayed for a clean score. Retrying after
## a loss eases the press count back to par (hints stay spent); replaying
## a won facade forfeits the unbanked win and starts at par at best.
reset_model : Model -> Model
reset_model = |m| if !reset_live(m) {
    { ..m, msg: "NOTICE: nothing to reset on this facade yet." }
} else {
    par = 2 * shutters(m)
    marks = if m.phase == "lost" { par } else if m.phase == "won" and m.marks < par { par } else { m.marks }
    { ..m, board: List.repeat(0, m.side * m.side), cx: 0, cy: 0, marks, phase: "in_progress", resets: m.resets + 1, msg: "", path: "${m.path}r" }
}

## Next banks a clean win and escalates a level, but each rung banks
## only once (banked_level rises past it; Hard, the top rung, repeats),
## so cycling back down to an easy facade cannot farm the bank. After
## a loss it eases a
## level and keeps the banked points; a mid-facade skip keeps the level
## and banks nothing. The seed always advances.
next_model : Model -> Model
next_model = |m| {
    banks = clean_win(m) and m.difficulty >= m.banked_level
    banked = if banks { m.banked + points(m) } else { m.banked }
    banked_level = if banks and m.difficulty < 3 { m.difficulty + 1 } else if banks { 3 } else { m.banked_level }
    difficulty = if clean_win(m) and m.difficulty < 3 { m.difficulty + 1 } else if m.phase == "lost" and m.difficulty > 1 { m.difficulty - 1 } else { m.difficulty }
    dealt = fresh(m.seed + 1, difficulty, banked, "${m.path}n", m.home_seed, m.home_difficulty)
    { ..dealt, banked_level }
}

## Level cycles the difficulty on this seed, but presses and hints spent
## stay spent, so cycling away and back refunds nothing.
level_model : Model -> Model
level_model = |m| {
    dealt = fresh(m.seed, 1 + m.difficulty % 3, m.banked, "${m.path}v", m.home_seed, m.home_difficulty)
    { ..dealt, banked_level: m.banked_level, marks: m.marks, hints: m.hints, resets: m.resets }
}

known : Str -> Bool
known = |key| key == "w" or key == "a" or key == "s" or key == "d" or key == "x" or key == "z" or key == "h" or key == "v" or key == "reset" or key == "next"

## `enforce` is off only when replaying a legacy tape (see restore):
## legacy hints were uncapped and there was no press budget. Junk input
## changes no game state and answers ERROR; a known command that cannot
## act here answers NOTICE and likewise changes nothing but the message.
update_mode : Model, Str, Bool -> Model
update_mode = |m, raw, enforce| {
    key = canonical(raw)
    if !known(key) { { ..m, msg: "ERROR: unknown command. Use a label from the Buttons row." } }
    else if key == "reset" { capped(reset_model(m)) }
    else if key == "next" { capped(next_model(m)) }
    else if m.phase != "in_progress" { { ..m, msg: "NOTICE: this facade is closed. Reset retries it, Next deals another." } }
    else if key == "v" { capped(level_model(m)) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { capped(step(m, key)) }
    else if key == "x" { capped(after_press(m.marks, mark(m, key), enforce)) }
    else if key == "z" { capped(mark(m, key)) }
    else if key == "h" { capped(after_press(m.marks, hint_mark(m, enforce), enforce)) }
    else { m }
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| update_mode(m, raw, Bool.True)

wants : Model -> Str
wants = |_m| "{}"

## Rows and columns whose shutter count already matches the clue.
satisfied : Model -> U64
satisfied = |m| {
    clues = clues_of(m.side, shut(m))
    List.count_if(RocList.indices(m.side), |r| (List.get(clues.rows, r) ?? 0) == (List.get(m.row_clues, r) ?? 0))
    + List.count_if(RocList.indices(m.side), |c| (List.get(clues.cols, c) ?? 0) == (List.get(m.col_clues, c) ?? 0))
}

## Live: 25 a satisfied row or column. A solve inside the budget pays
## 500, plus 25 for every shutter press under twice the shutter count
## (hints cost three presses). A solve past the budget (only a restored
## legacy tape can reach one) pays nothing.
points : Model -> U64
points = |m| {
    par = 2 * shutters(m)
    if m.phase != "won" { 25 * satisfied(m) } else if m.marks > press_budget(m) { 0 } else if m.marks >= par { 500 } else { 500 + 25 * (par - m.marks) }
}

grade : Model -> Str
grade = |m| if m.phase == "lost" or (m.phase == "won" and m.marks > press_budget(m)) { "F" }
    else if m.phase != "won" { "pending" }
    else if m.hints == 0 and m.resets == 0 and m.marks <= shutters(m) { "S" }
    else if m.marks <= 2 * shutters(m) and m.hints <= 1 { "A" }
    else if m.marks <= 2 * shutters(m) { "B" }
    else if m.marks <= press_budget(m) - shutters(m) { "C" }
    else { "D" }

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

## The message line is worked out from the state, so a replay shows the
## same; a transient ERROR/NOTICE from the last input takes its place.
notice : Model -> Str
notice = |m| {
    i = m.cy * m.side + m.cx
    if m.msg != "" { m.msg }
    else if m.phase == "won" and m.marks > press_budget(m) { "Assessed past the press budget: no points banked and no promotion. Reset retries it, Next deals another." }
    else if m.phase == "won" and m.difficulty < m.banked_level { "Assessed! This rung has already banked, so Next escalates without banking again; Reset replays this one from par." }
    else if m.phase == "won" { "Assessed! Every tenant keeps the sky. Next banks the points and deals a harder facade; Reset replays this one from par." }
    else if m.phase == "lost" { "Out of presses: the assessor closed this facade. Reset retries it from par, Next eases a level and keeps the banked points." }
    else if sharing(m) { "Two shutters share a wall. They never do." }
    else if any_over(m) { "Too many shutters, or a tenant in the dark, where ! shows." }
    else if m.marks == 0 and !List.any(m.board, |v| v != 0) { "Shutter rooms to match the row and column counts. Keep the tenants' diagonals clear." }
    else if (List.get(m.tenants, i) ?? 0) != 0 { "A tenant: open room, and its number counts the diagonals that reach the sky." }
    else { "A shutter blocks every diagonal that runs through it." }
}

## State-aware buttons: every bracketed label is a lowercase command the
## parser accepts verbatim, and only commands that act in this state are
## listed -- no wall-ward moves, no shuttering a tenant, no spent hints,
## no reset of an untouched facade, nothing but reset/next once closed.
buttons : Model -> Str
buttons = |m| if m.phase != "in_progress" {
    "Buttons: [reset] [next]"
} else {
    tenant_here = (List.get(m.tenants, m.cy * m.side + m.cx) ?? 0) != 0
    parts = [
        if m.cy > 0 { "[up]" } else { "" },
        if m.cx > 0 { "[left]" } else { "" },
        if m.cy + 1 < m.side { "[down]" } else { "" },
        if m.cx + 1 < m.side { "[right]" } else { "" },
        if tenant_here { "" } else { "[shutter]" },
        if tenant_here { "" } else { "[dot]" },
        if m.hints < hint_cap { "[hint]" } else { "" },
        "[level]",
        if reset_live(m) { "[reset]" } else { "" },
        "[next]",
    ]
    "Buttons: ${Str.join_with(List.keep_if(parts, |part| part != ""), " ")}"
}

view : Model -> Str
view = |m| {
    closed = total(shut(m))
    remaining = if m.marks >= press_budget(m) { 0 } else { press_budget(m) - m.marks }
    danger = if m.phase == "in_progress" and m.marks >= 2 * shutters(m) { "\nDANGER: the speed bonus is gone and ${remaining.to_str()} presses are left before the assessor closes this facade!" } else { "" }
    hint = "type w/a/s/d or up/left/down/right to move; x shutter, z dot, h hint (3 presses, ${hint_cap.to_str()} a facade), v level, r reset, n next"
    "WINDOW TAX  ${level_name(m)}  ${(m.banked + points(m)).to_str()} pts (banked ${m.banked.to_str()})  Grade ${grade(m)}\n${grid_text(m)}\nShutters ${closed.to_str()} of ${shutters(m).to_str()}  Presses ${m.marks.to_str()}/${press_budget(m).to_str()} (par ${(2 * shutters(m)).to_str()})  Hints ${m.hints.to_str()}/${hint_cap.to_str()}  Resets ${m.resets.to_str()}  Lines right ${satisfied(m).to_str()}/${(2 * m.side).to_str()}\nGOAL: shutter exactly ${shutters(m).to_str()} rooms matching every row and column clue, no two sharing a wall, tenants keeping their clear diagonals, before the presses run out; Next after a win banks the points and escalates.\n${notice(m)}${danger}\n${buttons(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty == 1 { "easy" } else if m.difficulty == 3 { "hard" } else { "normal" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    ar_lvl = level_name(m)
    ar_pts = (m.banked + points(m)).to_str()
    ar_elig_json = if m.hints == 0 and (m.phase != "won" or clean_win(m)) { "true" } else { "false" }
    ar_summary = "Window Tax ${m.phase} on ${ar_lvl}, ${ar_pts} points"
    ar_result = "{\"app_id\":\"window-tax\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${ar_pts},\"outcome\":\"${m.phase}\",\"leaderboard_eligible\":${ar_elig_json},\"level\":\"${ar_lvl}\",\"difficulty\":${m.difficulty.to_str()},\"moves\":${m.marks.to_str()},\"hints\":${m.hints.to_str()},\"summary\":\"${ar_summary}\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${ar_pts},\"p1\":${ar_pts},\"marks\":${m.marks.to_str()},\"shutters\":${shutters(m).to_str()},\"tenants\":${tenant_count(m).to_str()},\"banked\":${m.banked.to_str()},\"hints\":${m.hints.to_str()},\"resets\":${m.resets.to_str()},\"app_result\":${ar_result}}"
}

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# The header holds the seed and level the session started on; the tape
# holds every accepted input, transitions included, so restore replays
# the whole session and banked points, hints and resets are re-derived
# from play that actually happened. A forged tape can only reach states
# real play reaches, and junk on the tape fails the replay outright.
# Legacy snapshots are the same format with a single-facade tape, so
# they restore exactly as before.
snapshot : Model -> Str
snapshot = |m| Tape.write("WT1", m.home_seed, m.home_difficulty, m.path)

## A tape dealt before the press budget and hint cap existed could
## toggle or hint past them and still be in progress; replay such a
## tape under the old rules so legacy snapshots restore exactly, then
## live play enforces the budget and cap again (and a finish past the
## budget banks nothing, per clean_win).
restore : Str -> Model
restore = |text| match Tape.replay(text, "WT1", { seeds: seed_count, levels: 3, budget: max_path }, start, |m, key| update(m, 1, key), snapshot) {
    Ok(m) => m
    Err(_) => Tape.replay(text, "WT1", { seeds: seed_count, levels: 3, budget: max_path }, start, |m, key| update_mode(m, key, Bool.False), snapshot) ?? init(0)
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
    harder.difficulty == 3 and harder.side == 7 and List.len(harder.board) == 49 and play(harder, "dv").difficulty == 1 and play(init(0), "vvv").difficulty == 2 and play(init(0), "vvv").marks == 0 and restore(snapshot(play(init(0), "vvv"))) == play(init(0), "vvv")
}
expect Str.contains(view(init(0)), "[.] .  . (3) .  .   2\n .  .  .  .  . (4)  2\n")
expect update(play(init(0), route_zero), 1, "reset").marks == 16 and update(play(init(0), route_zero), 1, "reset").board == init(0).board and update(play(init(0), route_zero), 1, "x").phase == "won" and Str.contains(view(update(play(init(0), route_zero), 1, "x")), "NOTICE: this facade is closed")
expect update(play(init(0), "vvx"), 1, "reset").difficulty == 1 and update(play(init(0), "vvx"), 1, "reset").marks == 1 and update(play(init(0), "vvx"), 1, "reset").board == start(0, 1).board
expect init(95) == init(5) and restore(snapshot(play(init(5), "vxdz"))) == play(init(5), "vxdz")
expect restore("${snapshot(play(init(0), "x"))}q") == init(0)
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
    nxt.seed == 1 and nxt.difficulty == 3 and nxt.side == 7 and nxt.phase == "in_progress" and nxt.banked == 700 and restore(snapshot(nxt)) == nxt and update(init(0), 1, "next").seed == 1 and update(init(0), 1, "next").difficulty == 2 and update(init(0), 1, "next").banked == 0
}
expect points(init(0)) > 0 and satisfied(play(init(0), route_zero)) == 12

# Declared buttons, typed words and capitals are the same commands on every
# surface, and the view declares the goal, the budget and the button row.
expect update(init(0), 1, "Down").path == "s" and update(init(0), 1, "Right").path == "d" and update(init(0), 1, "Up").path == "" and Str.contains(view(update(init(0), 1, "Up")), "NOTICE: the facade ends there") and update(init(0), 1, "X").marks == 1 and update(init(0), 1, "Shutter").marks == 1 and List.get(update(init(0), 1, "Dot").board, 0) == Ok(2) and update(init(0), 1, "Hint") == play(init(0), "h") and update(init(0), 1, "Level").difficulty == 3 and update(init(0), 1, "Next").seed == 1 and update(play(init(0), "x"), 1, "Reset").board == init(0).board and update(play(init(0), "x"), 1, "Reset").marks == 1
expect Str.contains(view(init(0)), "Buttons: [down] [right] [shutter] [dot] [hint] [level] [next]") and Str.contains(view(init(0)), "GOAL: shutter exactly 8 rooms") and Str.contains(view(init(0)), "Presses 0/24 (par 16)") and Str.contains(view(init(0)), "Grade pending")
# A hint opens a wrongly shuttered room before placing a true one.
expect {
    helped = play(init(0), "xh")
    helped.board == init(0).board and helped.marks == 4 and helped.cx == 0 and restore(snapshot(helped)) == helped
}
# Past par the view warns DANGER with the presses left, still in progress.
expect {
    warned = play(init(0), "xxxxxxxxxxxxxxxx")
    warned.phase == "in_progress" and warned.marks == 16 and Str.contains(view(warned), "DANGER:") and Str.contains(view(warned), "8 presses are left")
}
# Playing to a loss: the 25th press spends past the budget of 24, play
# stops there, and Reset and Next both work from the loss.
expect {
    lost = play(init(0), "xxxxxxxxxxxxxxxxxxxxxxxxx")
    lost.phase == "lost" and lost.marks == 25 and play(lost, "x").marks == 25 and Str.contains(view(play(lost, "x")), "NOTICE: this facade is closed") and Str.contains(view(lost), "Out of presses") and Str.contains(view(lost), "Grade F") and Str.contains(view(lost), "Buttons: [reset] [next]") and update(lost, 1, "reset").phase == "in_progress" and update(lost, 1, "reset").marks == 16 and update(lost, 1, "reset").board == init(0).board and update(lost, 1, "next").seed == 1 and update(lost, 1, "next").difficulty == 1 and restore(snapshot(lost)) == lost
}
# Hints are capped at three, so a win still needs the player's own
# presses: three hints plus five shutters, grade B, banked on Next.
expect {
    won = play(init(0), "hhhdddxsaaaaxsddddxssaaaaxddx")
    won.phase == "won" and won.hints == 3 and won.marks == 14 and points(won) == 550 and grade(won) == "B" and update(won, 1, "next").banked == 550 and update(won, 1, "next").difficulty == 3 and restore(snapshot(won)) == won
}
# A legacy tape that toggled past the budget before it existed restores
# exactly as it was dealt, in progress with every press on the tape.
expect {
    legacy = restore("WT1102xxxxxxxxxxxxxxxxxxxxxxxxxxxxxx")
    legacy.phase == "in_progress" and legacy.marks == 30 and snapshot(legacy) == "WT1102xxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"
}

# Junk input: ERROR, and no game state moves, in progress or closed.
expect {
    junk = update(init(0), 1, "frobnicate")
    junk.board == init(0).board and junk.marks == 0 and junk.path == "" and junk.cx == 0 and junk.phase == "in_progress" and Str.contains(view(junk), "ERROR: unknown command") and update(play(init(0), route_zero), 1, "xyzzy").phase == "won" and Str.contains(view(update(init(0), 1, "")), "ERROR:")
}
# Buttons are state-aware and verbatim: no wall-ward or tenant buttons,
# no reset on an untouched facade, only reset/next once closed, and
# every listed label is accepted by the parser as written.
expect {
    tenant = play(init(0), "ddd")
    !Str.contains(view(init(0)), "[up]") and !Str.contains(view(init(0)), "[reset]") and Str.contains(view(tenant), "Buttons: [left] [down] [right] [hint] [level] [reset] [next]") and Str.contains(view(play(init(0), route_zero)), "Buttons: [reset] [next]") and update(init(0), 1, "down").path == "s" and update(init(0), 1, "shutter").marks == 1 and update(init(0), 1, "dot").path == "z" and update(init(0), 1, "hint").hints == 1 and update(init(0), 1, "level").difficulty == 3 and update(init(0), 1, "next").seed == 1 and update(play(init(0), "x"), 1, "reset").resets == 1
}
# The fourth hint is refused with a NOTICE, and reset refunds neither
# presses nor hints: a revealed shutter replayed after reset is paid for.
expect {
    capped_hint = play(init(0), "hhhh")
    reset_hint = update(play(init(0), "h"), 1, "reset")
    capped_hint.hints == 3 and capped_hint.marks == 9 and capped_hint.board == play(init(0), "hhh").board and Str.contains(view(capped_hint), "NOTICE: no hints left") and reset_hint.board == init(0).board and reset_hint.marks == 3 and reset_hint.hints == 1 and play(reset_hint, "h").hints == 2 and play(reset_hint, "h").marks == 6 and restore(snapshot(reset_hint)) == reset_hint
}
# Replaying a won facade after reset cannot farm the clean score, and
# cycling the level away and back refunds no presses or hints.
expect {
    replayed = play(update(play(init(0), route_zero), 1, "reset"), route_zero)
    cycled = play(init(0), "hxvvv")
    replayed.phase == "won" and replayed.marks == 24 and points(replayed) == 500 and grade(play(init(0), route_zero)) == "S" and cycled.difficulty == 2 and cycled.marks == 4 and cycled.hints == 1 and restore(snapshot(replayed)) == replayed
}
# Banked points survive a loss, Next after the loss eases a level, and
# the whole session tape restores the banked state exactly.
expect {
    banked = update(play(init(0), route_zero), 1, "next")
    lost_hard = play(banked, "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx")
    eased = update(lost_hard, 1, "next")
    banked.banked == 700 and lost_hard.phase == "lost" and eased.difficulty == 2 and eased.seed == 2 and eased.banked == 700 and restore(snapshot(eased)) == eased
}
# Each rung banks once: winning the Tutorial, escalating, cycling back
# down and winning it again banks nothing the second time.
expect {
    first = update(play(init(0), route_tutorial), 1, "next")
    again = update(play(first, "vvxsddxsddxsaxsdx"), 1, "next")
    first.banked == 625 and first.difficulty == 2 and again.banked == 625 and again.difficulty == 2 and restore(snapshot(again)) == again
}
# The seed deals different facades, seed 0 keeps its legacy deal, and a
# forged tape claiming banked points outright restores to a fresh game.
expect init(0).truth != init(1).truth and init(0).tenants != init(1).tenants and restore("WT1102bbbb") == init(0) and restore("WT1102nnnn") == play(init(0), "nnnn")
# Legacy tapes past the hint cap restore exactly, but a legacy finish
# past the press budget scores nothing, banks nothing, escalates nothing.
expect {
    legacy_hints = restore("WT1102hhhhhhhh")
    legacy_finish = play(restore("WT1102xxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"), route_zero)
    legacy_hints.phase == "won" and legacy_hints.marks == 24 and legacy_hints.hints == 8 and snapshot(legacy_hints) == "WT1102hhhhhhhh" and legacy_finish.phase == "won" and legacy_finish.marks == 38 and points(legacy_finish) == 0 and grade(legacy_finish) == "F" and update(legacy_finish, 1, "next").banked == 0 and update(legacy_finish, 1, "next").difficulty == 2
}

# Oracle: Dynamic Cohort reflects live difficulty changes in records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "v")
    m_easy = update(m_hard, 1, "v")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_norm), "\"score_multiplier_pct\":100")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

expect {
    ar_init_rec = records(init(0))
    ar_won_rec = records(play(init(0), route_zero))
    ar_hint_rec = records(play(init(0), "h"))
    Str.contains(ar_init_rec, "\"app_result\"")
    and Str.contains(ar_init_rec, "\"app_id\":\"window-tax\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"completion\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_won_rec, "\"outcome\":\"won\"")
    and Str.contains(ar_hint_rec, "\"leaderboard_eligible\":false")
}
