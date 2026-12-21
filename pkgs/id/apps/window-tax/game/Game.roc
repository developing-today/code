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
Model : {
    seed : U64, difficulty : U64, side : U64, truth : List(U64), tenants : List(U64),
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
    rows = List.map(indices(n), |r| total(List.sublist(grid, { start: r * n, len: n })))
    cols = List.map(indices(n), |c| List.fold(indices(n), 0, |a, r| a + (List.get(grid, r * n + c) ?? 0)))
    { rows, cols }
}

## Every row pattern with no two shutters side by side.
patterns : U64 -> List(List(U64))
patterns = |n| List.fold(indices(n), [[]], |acc, _k| List.fold(acc, [], |out, p| {
    with_off = List.append(out, List.append(p, 0))
    if (List.last(p) ?? 0) == 0 { List.append(with_off, List.append(p, 1)) } else { with_off }
}))

## Every tenant placed so far can still see exactly its number of diagonals.
tenants_hold : Puzzle, List(U64), U64 -> Bool
tenants_hold = |pz, grid, upto| {
    n = pz.side
    !List.any(indices(upto * n), |i| {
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
    open_tenants = !List.any(indices(n), |c| (List.get(p, c) ?? 0) == 1 and (List.get(pz.tenants, r * n + c) ?? 0) != 0)
    apart = r == 0 or !List.any(indices(n), |c| (List.get(p, c) ?? 0) == 1 and (List.get(grid, (r - 1) * n + c) ?? 0) == 1)
    cols_ok = !List.any(indices(n), |c| (List.get(colsum, c) ?? 0) + (List.get(p, c) ?? 0) > (List.get(pz.col_clues, c) ?? 0))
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
        d = sample(acc.rng, n * n)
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
        d = sample(rng, n * n)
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
tutorial_truth = List.map(indices(25), |i| if i == 0 or i == 7 or i == 14 or i == 18 or i == 24 { 1 } else { 0 })

Dealt : { truth : List(U64), puzzle : Puzzle }

deal : U64, U64 -> Dealt
deal = |seed, difficulty| {
    n = side_of(difficulty)
    if difficulty == 1 {
        truth = tutorial_truth
        clues = clues_of(n, truth)
        tenants = List.map(indices(n * n), |i| if i == 8 or i == 12 or i == 20 { daylight(n, truth, i) } else { 0 })
        { truth, puzzle: { side: n, row_clues: clues.rows, col_clues: clues.cols, tenants } }
    } else {
        placed = place(n, { rng: seed + 1, grid: List.repeat(0, n * n) }, shutters_of(difficulty), 400)
        clues = clues_of(n, placed.grid)
        bare = { side: n, row_clues: clues.rows, col_clues: clues.cols, tenants: List.repeat(0, n * n) }
        { truth: placed.grid, puzzle: move_in(bare, placed.grid, placed.rng, 400) }
    }
}

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    dealt = deal(s, difficulty)
    pz = dealt.puzzle
    {
        seed: s, difficulty, side: pz.side, truth: dealt.truth, tenants: pz.tenants,
        row_clues: pz.row_clues, col_clues: pz.col_clues, board: List.repeat(0, pz.side * pz.side),
        cx: 0, cy: 0, marks: 0, phase: "in_progress", path: "",
    }
}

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
    List.any(indices(m.side * m.side), |i| (List.get(s, i) ?? 0) == 1 and shut_beside(m.side, s, i) > 0)
}

## A tenant left with fewer clear diagonals than it shows.
too_dark : Model, U64 -> Bool
too_dark = |m, i| {
    want = List.get(m.tenants, i) ?? 0
    want != 0 and daylight(m.side, shut(m), i) < want
}

any_over : Model -> Bool
any_over = |m| List.any(row_over(m), |b| b) or List.any(col_over(m), |b| b) or List.any(indices(m.side * m.side), |i| too_dark(m, i))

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
        { ..m, cx, cy, path: "${m.path}${key}" }
    }
}

## X shutters or opens a room; Z puts or clears a dot. Tenants' rooms stay open.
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
        marked = { ..m, board, marks: counted, path: "${m.path}${key}" }
        if shut(marked) == m.truth { { ..marked, phase: "won" } } else { marked }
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

## 500 for a solve, plus 25 for every shutter press under twice the shutter count.
points : Model -> U64
points = |m| {
    par = 2 * shutters(m)
    if m.phase != "won" { 0 } else if m.marks >= par { 500 } else { 500 + 25 * (par - m.marks) }
}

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
    if m.phase == "won" { "Assessed! Every tenant keeps the sky." }
    else if m.phase == "lost" { "Out of moves. Reset to retry." }
    else if sharing(m) { "Two shutters share a wall. They never do." }
    else if any_over(m) { "Too many shutters, or a tenant in the dark, where ! shows." }
    else if m.path == "" { "Shutter rooms to match the row and column counts. Keep the tenants' diagonals clear." }
    else if (List.get(m.tenants, i) ?? 0) != 0 { "A tenant: open room, and its number counts the diagonals that reach the sky." }
    else { "A shutter blocks every diagonal that runs through it." }
}

view : Model -> Str
view = |m| {
    closed = total(shut(m))
    hint = if m.path == "" { "WASD move  X shutter  Z dot  V level before play" } else { "WASD move  X shutter  Z dot" }
    "WINDOW TAX  ${level_name(m)}  ${points(m).to_str()} pts\n${grid_text(m)}\nShutters ${closed.to_str()} of ${shutters(m).to_str()}  Presses ${m.marks.to_str()}\n${notice(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| {
    pts = points(m).to_str()
    result = "{\"app_id\":\"window-tax\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Window Tax ${m.phase} on ${level_name(m)}, ${pts} points\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${pts},\"p1\":${pts},\"marks\":${m.marks.to_str()},\"shutters\":${shutters(m).to_str()},\"tenants\":${tenant_count(m).to_str()},\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |state, b| update(state, 1, as_text([b])))

# The header holds the seed and the level; the tape holds every accepted
# input, so restore deals the same facade and replays every mark.
snapshot : Model -> Str
snapshot = |m| "WT1${(m.seed + 10).to_str()}${m.difficulty.to_str()}${m.path}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 6 or List.len(bytes) > 6 + max_path or List.take_first(bytes, 3) != Str.to_utf8("WT1") {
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

set_cells : List(U64) -> List(U64)
set_cells = |cells| List.keep_if(indices(List.len(cells)), |i| (List.get(cells, i) ?? 0) != 0)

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
expect restore("${snapshot(play(init(0), "x"))}q") == init(0)
expect restore("WT1104") == init(0) and restore("WT1002") == init(0) and restore("WT1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"p1\":700") and Str.contains(view(play(init(0), route_zero)), "Assessed!")
