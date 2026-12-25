import lib.RocJson
import lib.Pointer
import lib.RocList
import lib.RocText

## Nonogram Picross: fill a square grid so every row and column matches its
## run-length clue, and the filled cells draw the hidden picture.
##
## Cells are row-major indices; text commands use 1-based rows and columns.
## A cell is unknown (0), filled (1) or marked empty (2). The seed picks a
## picture from the bank and one of its eight rotations or reflections;
## at deal time a line solver must determine every cell from the clues
## alone, which proves the clues have exactly one solution. A picture that
## fails the check is skipped. The game is won when the filled cells equal
## the picture.
##
## Every move is a pure transition. An illegal move (out of range,
## malformed, a cell already in that state, or any move after the win)
## returns the state unchanged.

Picture : { name : Str, rows : List(Str) }

Model : {
    seed : U64,
    size_pref : U64,
    name : Str,
    transform : U64,
    size : U64,
    solution : List(Bool),
    row_clues : List(List(U64)),
    col_clues : List(List(U64)),
    cells : List(U8),
    history : List(Str),
    unique : Bool,
    won : Bool,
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

## ---- puzzle bank -----------------------------------------------------------

bank : List(Picture)
bank = [
    { name: "heart", rows: [".#.#.", "#####", "#####", ".###.", "..#.."] },
    { name: "arrow", rows: ["..#..", ".###.", "#####", "..#..", "..#.."] },
    { name: "house", rows: ["..#..", ".###.", "#####", "#.#.#", "###.#"] },
    { name: "cup", rows: ["#####", "#####", ".###.", "..#..", ".###."] },
    {
        name: "cat",
        rows: [
            "#........#",
            "##......##",
            "###....###",
            "##########",
            "#.##..##.#",
            "##########",
            "####..####",
            ".###..###.",
            "..######..",
            "...####...",
        ],
    },
    {
        name: "tree",
        rows: [
            "....##....",
            "...####...",
            "..######..",
            "...####...",
            "..######..",
            ".########.",
            "##########",
            "....##....",
            "....##....",
            "..######..",
        ],
    },
    {
        name: "boat",
        rows: [
            "....#.....",
            "....##....",
            "....###...",
            "....####..",
            "....#####.",
            "....#.....",
            "##########",
            ".########.",
            "..######..",
            "..........",
        ],
    },
    {
        name: "mushroom",
        rows: [
            ".....#####.....",
            "...#########...",
            "..###..##..##..",
            ".####..##..###.",
            "###############",
            "##..#######..##",
            "##..#######..##",
            "###############",
            ".#############.",
            "....#######....",
            "....##.#.##....",
            "....#######....",
            "....##...##....",
            "....#######....",
            ".....#####.....",
        ],
    },
    {
        name: "fish",
        rows: [
            "...............",
            "......####.....",
            "....########...",
            "...##########..",
            "#.###########..",
            "#####.#########",
            "###############",
            "#####.###.#####",
            "#.############.",
            "...##########..",
            "....########...",
            "......####.....",
            ".......##......",
            "......###......",
            "...............",
        ],
    },
]

## ---- deal --------------------------------------------------------------------

init : U64 -> Model
init = |seed| deal(seed, 0)

## Deal from the pictures of the requested size (0 = any size). The seed
## picks the starting picture and the transform; pictures that fail the
## unique-solution check are skipped.
deal : U64, U64 -> Model
deal = |seed, pref| {
    pool = List.keep_if(bank, |p| pref == 0 or List.len(p.rows) == pref)
    count = List.len(pool)
    if count == 0 {
        deal(seed, 0)
    } else {
        start = seed % count
        transform = (seed / count) % 8
        first_try = build(seed, pref, transform, List.get(pool, start) ?? { name: "", rows: [] })
        try_from(pool, seed, pref, transform, start, 0, first_try)
    }
}

try_from : List(Picture), U64, U64, U64, U64, U64, Model -> Model
try_from = |pool, seed, pref, transform, start, offset, fallback| {
    count = List.len(pool)
    if offset >= count {
        fallback
    } else {
        picture = List.get(pool, (start + offset) % count) ?? { name: "", rows: [] }
        model = build(seed, pref, transform, picture)
        if model.unique { model } else { try_from(pool, seed, pref, transform, start, offset + 1, fallback) }
    }
}

build : U64, U64, U64, Picture -> Model
build = |seed, pref, transform, picture| {
    n = List.len(picture.rows)
    solution = transformed(picture.rows, n, transform)
    row_clues = List.map(RocList.range(0, n), |r| runs(row_of_bools(solution, n, r)))
    col_clues = List.map(RocList.range(0, n), |c| runs(col_of_bools(solution, n, c)))
    {
        seed,
        size_pref: pref,
        name: picture.name,
        transform,
        size: n,
        solution,
        row_clues,
        col_clues,
        cells: List.repeat(0, n * n),
        history: [],
        unique: n > 0 and clues_unique(n, row_clues, col_clues, solution),
        won: Bool.False,
    }
}

## One of the eight rotations and reflections of a square picture.
transformed : List(Str), U64, U64 -> List(Bool)
transformed = |rows, n, t| {
    bytes = List.map(rows, Str.to_utf8)
    List.map(RocList.range(0, n * n), |i| {
        r = i / n
        c = i % n
        last = n - 1
        src =
            if t == 1 {
                { r: c, c: last - r }
            } else if t == 2 {
                { r: last - r, c: last - c }
            } else if t == 3 {
                { r: last - c, c: r }
            } else if t == 4 {
                { r, c: last - c }
            } else if t == 5 {
                { r: last - r, c }
            } else if t == 6 {
                { r: c, c: r }
            } else if t == 7 {
                { r: last - c, c: last - r }
            } else {
                { r, c }
            }
        byte = List.get(List.get(bytes, src.r) ?? [], src.c) ?? 0
        byte == 35
    })
}

row_of_bools : List(Bool), U64, U64 -> List(Bool)
row_of_bools = |grid, n, r| List.sublist(grid, { start: r * n, len: n })

col_of_bools : List(Bool), U64, U64 -> List(Bool)
col_of_bools = |grid, n, c| List.map(RocList.range(0, n), |r| List.get(grid, r * n + c) ?? Bool.False)

## Run lengths of the filled cells in a line.
runs : List(Bool) -> List(U64)
runs = |line| {
    done = List.fold(line, { out: [], run: 0 }, |acc, filled| {
        if filled {
            { out: acc.out, run: acc.run + 1 }
        } else if acc.run > 0 {
            { out: List.append(acc.out, acc.run), run: 0 }
        } else {
            acc
        }
    })
    if done.run > 0 { List.append(done.out, done.run) } else { done.out }
}

## ---- unique-solution check ---------------------------------------------------

## The clues have exactly one solution when repeated line solving settles
## every cell, and the settled grid is the picture.
clues_unique : U64, List(List(U64)), List(List(U64)), List(Bool) -> Bool
clues_unique = |n, row_clues, col_clues, solution| {
    result = solve_grid(n, row_clues, col_clues, List.repeat(0, n * n), n * n + 1)
    result.ok
    and List.all(result.grid, |v| v != 0)
    and List.map(result.grid, |v| v == 1) == solution
}

solve_grid : U64, List(List(U64)), List(List(U64)), List(U8), U64 -> { ok : Bool, grid : List(U8) }
solve_grid = |n, row_clues, col_clues, grid, budget| {
    after_rows = List.fold(RocList.range(0, n), { ok: Bool.True, grid, changed: Bool.False }, |acc, r| {
        if !acc.ok {
            acc
        } else {
            line = List.sublist(acc.grid, { start: r * n, len: n })
            match line_solve(List.get(row_clues, r) ?? [], line) {
                Ok(next) => {
                    if next == line {
                        acc
                    } else {
                        { ok: Bool.True, grid: set_row(acc.grid, n, r, next), changed: Bool.True }
                    }
                }
                Err(_) => { ok: Bool.False, grid: acc.grid, changed: acc.changed }
            }
        }
    })
    after_cols = List.fold(RocList.range(0, n), after_rows, |acc, c| {
        if !acc.ok {
            acc
        } else {
            line = col_of(acc.grid, n, c)
            match line_solve(List.get(col_clues, c) ?? [], line) {
                Ok(next) => {
                    if next == line {
                        acc
                    } else {
                        { ok: Bool.True, grid: set_col(acc.grid, n, c, next), changed: Bool.True }
                    }
                }
                Err(_) => { ok: Bool.False, grid: acc.grid, changed: acc.changed }
            }
        }
    })
    if !after_cols.ok or !after_cols.changed or budget == 0 {
        { ok: after_cols.ok, grid: after_cols.grid }
    } else {
        solve_grid(n, row_clues, col_clues, after_cols.grid, budget - 1)
    }
}

## Everything one line's clue forces, given what is already known (0
## unknown, 1 filled, 2 empty), or Err when the line cannot match its clue.
##
## fwd[i][j]: the first i cells can hold exactly the first j runs.
## bwd[i][j]: the cells from i on can hold exactly runs j and later.
line_solve : List(U64), List(U8) -> Try(List(U8), [Contradiction])
line_solve = |clue, line| {
    n = List.len(line)
    k = List.len(clue)
    can_empty_at = |i| (List.get(line, i) ?? 0) != 1
    can_fill_at = |i| (List.get(line, i) ?? 0) != 2
    fillable = |s, len| len > 0 and s + len <= n and List.all(RocList.range(s, s + len), can_fill_at)
    clue_at = |j| List.get(clue, j) ?? 0
    first_row = List.map(RocList.range(0, k + 1), |j| j == 0)
    fwd = List.fold(RocList.range(1, n + 1), [first_row], |acc, i| {
        row = List.map(RocList.range(0, k + 1), |j| {
            if at2(acc, i - 1, j) and can_empty_at(i - 1) {
                Bool.True
            } else if j == 0 {
                Bool.False
            } else {
                len = clue_at(j - 1)
                if len > i or !(fillable(i - len, len)) {
                    Bool.False
                } else {
                    s = i - len
                    if s == 0 { j == 1 } else { at2(acc, s - 1, j - 1) and can_empty_at(s - 1) }
                }
            }
        })
        List.append(acc, row)
    })
    ## bwd_rev[t] is bwd[n - t].
    last_row = List.map(RocList.range(0, k + 1), |j| j == k)
    bwd_rev = List.fold(RocList.range(1, n + 1), [last_row], |acc, t| {
        i = n - t
        at_b = |x, j| at2(acc, n - x, j)
        row = List.map(RocList.range(0, k + 1), |j| {
            if at_b(i + 1, j) and can_empty_at(i) {
                Bool.True
            } else if j >= k {
                Bool.False
            } else {
                len = clue_at(j)
                if !(fillable(i, len)) {
                    Bool.False
                } else if i + len == n {
                    j + 1 == k
                } else {
                    can_empty_at(i + len) and at_b(i + len + 1, j + 1)
                }
            }
        })
        List.append(acc, row)
    })
    bwd = |x, j| at2(bwd_rev, n - x, j)
    placed = |j, s| {
        len = clue_at(j)
        left = if s == 0 { j == 0 } else { at2(fwd, s - 1, j) and can_empty_at(s - 1) }
        right = if s + len == n { j + 1 == k } else { can_empty_at(s + len) and bwd(s + len + 1, j + 1) }
        fillable(s, len) and left and right
    }
    settled = List.map(RocList.range(0, n), |c| {
        empty_ok = can_empty_at(c) and List.any(RocList.range(0, k + 1), |j| at2(fwd, c, j) and bwd(c + 1, j))
        fill_ok = List.any(RocList.range(0, k), |j| {
            len = clue_at(j)
            low = if c + 1 > len { c + 1 - len } else { 0 }
            high = if n >= len { min_u64(c, n - len) + 1 } else { 0 }
            List.any(RocList.range(low, high), |s| placed(j, s))
        })
        if !empty_ok and !fill_ok {
            3
        } else if !empty_ok {
            1
        } else if !fill_ok {
            2
        } else {
            0
        }
    })
    if List.any(settled, |v| v == 3) { Err(Contradiction) } else { Ok(settled) }
}

at2 : List(List(Bool)), U64, U64 -> Bool
at2 = |grid, i, j| List.get(List.get(grid, i) ?? [], j) ?? Bool.False

col_of : List(U8), U64, U64 -> List(U8)
col_of = |grid, n, c| List.map(RocList.range(0, n), |r| List.get(grid, r * n + c) ?? 0)

set_row : List(U8), U64, U64, List(U8) -> List(U8)
set_row = |grid, n, r, line| List.concat(List.concat(List.take_first(grid, r * n), line), List.drop_first(grid, (r + 1) * n))

set_col : List(U8), U64, U64, List(U8) -> List(U8)
set_col = |grid, n, c, line| List.fold(RocList.range(0, n), grid, |acc, r| set_at(acc, r * n + c, List.get(line, r) ?? 0))

## ---- moves -------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = RocText.lowercase(List.get(args, 0) ?? "")
    if (command == "undo" or command == "u") and List.len(args) == 1 {
        undo_move(model)
    } else if (command == "hint" or command == "h") and List.len(args) == 1 {
        apply_move(model, "hint")
    } else if command == "next" and List.len(args) == 1 {
        if model.won { deal(model.seed + 1, if model.size == 5 { 10 } else { 15 }) } else { model }
    } else if command == "reset" and List.len(args) == 1 {
        if List.is_empty(model.history) { model } else { deal(model.seed, model.size_pref) }
    } else if command == "new" and (List.len(args) == 2 or List.len(args) == 3) {
        new_game(model, List.get(args, 1) ?? "", List.get(args, 2) ?? "0")
    } else if command == "" {
        model
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else {
        apply_move(model, Str.join_with(List.map(args, RocText.lowercase), " "))
    }
}

new_game : Model, Str, Str -> Model
new_game = |model, seed_text, size_text| match U64.from_str(seed_text) {
    Ok(seed) => match U64.from_str(size_text) {
        Ok(pref) => if pref == 0 or pref == 5 or pref == 10 or pref == 15 { deal(seed, pref) } else { model }
        Err(_) => model
    }
    Err(_) => model
}

## Take back the last recorded move by replaying the rest.
undo_move : Model -> Model
undo_move = |model|
    if model.won or List.is_empty(model.history) {
        model
    } else {
        List.fold(List.drop_last(model.history, 1), deal(model.seed, model.size_pref), |m, move| apply_move(m, move))
    }

## Apply one canonical move and record it, or return the model unchanged.
## A hint fills the first picture cell still unfilled and is recorded as
## "hint", so snapshots replay it and the score can charge for it.
apply_move : Model, Str -> Model
apply_move = |model, move| {
    if model.won {
        model
    } else if move == "hint" {
        target = List.fold(RocList.range(0, model.size * model.size), model.size * model.size, |found, i| {
            if found == model.size * model.size and (List.get(model.solution, i) ?? Bool.False) and (List.get(model.cells, i) ?? 0) != 1 { i } else { found }
        })
        if target >= model.size * model.size {
            model
        } else {
            cells = set_at(model.cells, target, 1)
            { ..model, cells, history: List.append(model.history, "hint"), won: List.map(cells, |v| v == 1) == model.solution }
        }
    } else {
        match next_cells(model, move) {
            Ok(cells) => {
                if cells == model.cells {
                    model
                } else {
                    won = List.map(cells, |v| v == 1) == model.solution
                    { ..model, cells, history: List.append(model.history, move), won }
                }
            }
            Err(_) => model
        }
    }
}

next_cells : Model, Str -> Try(List(U8), [Illegal])
next_cells = |model, move| {
    args = Str.split_on(move, " ")
    command = List.get(args, 0) ?? ""
    n = model.size
    if List.len(args) == 3 and (command == "fill" or command == "mark" or command == "clear") {
        r = coord(List.get(args, 1) ?? "", n)
        c = coord(List.get(args, 2) ?? "", n)
        if r >= n or c >= n {
            Err(Illegal)
        } else {
            value = if command == "fill" { 1 } else if command == "mark" { 2 } else { 0 }
            Ok(set_at(model.cells, r * n + c, value))
        }
    } else if List.len(args) == 3 and command == "row" {
        r = coord(List.get(args, 1) ?? "", n)
        pattern = Str.to_utf8(List.get(args, 2) ?? "")
        if r >= n or List.len(pattern) != n or !(List.all(pattern, |b| b == 35 or b == 120 or b == 46)) {
            Err(Illegal)
        } else {
            line = List.map(pattern, |b| if b == 35 { 1 } else if b == 120 { 2 } else { 0 })
            Ok(set_row(model.cells, n, r, line))
        }
    } else {
        Err(Illegal)
    }
}

## A 1-based row or column number as a 0-based index, or `n` when invalid.
coord : Str, U64 -> U64
coord = |text, n| match U64.from_str(text) {
    Ok(v) => if v >= 1 and v <= n { v - 1 } else { n }
    Err(_) => n
}

## A primary click toggles fill and a secondary click toggles the empty mark;
## x is the column and y the row, both 0-based.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        tap = Pointer.read(event)
        button = tap.button
        valid = tap.release and tap.is_click and (button == "primary" or button == "secondary")
        x = tap.x
        y = tap.y
        height = List.fold(model.col_clues, 1, |acc, clue| max_u64(acc, List.len(clue)))
        if valid and (y == model.size or y == model.size + height + 5) {
            ## Button row under the grid: [Undo] [Hint] [Next] [Reset]
            ## [New 5] [New 10] [New 15], by character column.
            if x < 7 { undo_move(model) }
            else if x < 14 { apply_move(model, "hint") }
            else if x < 21 { update(model, 0, "next") }
            else if x < 29 { update(model, 0, "reset") }
            else if x < 37 { deal(model.seed + 1, 5) }
            else if x < 46 { deal(model.seed + 1, 10) }
            else if x < 54 { deal(model.seed + 1, 15) }
            else { model }
        } else if !valid or x >= model.size or y >= model.size {
            model
        } else {
            current = List.get(model.cells, y * model.size + x) ?? 0
            spot = "${(y + 1).to_str()} ${(x + 1).to_str()}"
            move =
                if button == "primary" {
                    if current == 1 { "clear ${spot}" } else { "fill ${spot}" }
                } else if current == 2 {
                    "clear ${spot}"
                } else {
                    "mark ${spot}"
                }
            apply_move(model, move)
        }
    }
    Err(_) => model
}

## ---- arcade score ------------------------------------------------------------

## Live feedback: correct fills and finished lines pay, wrong fills
## and hints cost. Derived from the cells, so replay needs no field.
mistakes : Model -> U64
mistakes = |model| List.count_if(RocList.range(0, model.size * model.size), |i| (List.get(model.cells, i) ?? 0) == 1 and !(List.get(model.solution, i) ?? Bool.False))

lines_done : Model -> U64
lines_done = |model| {
    n = model.size
    rows = List.count_if(RocList.range(0, n), |r| line_done(List.sublist(model.cells, { start: r * n, len: n }), List.get(model.row_clues, r) ?? []))
    cols = List.count_if(RocList.range(0, n), |c| line_done(col_of(model.cells, n, c), List.get(model.col_clues, c) ?? []))
    rows + cols
}

score : Model -> U64
score = |model| {
    correct = List.count_if(RocList.range(0, model.size * model.size), |i| (List.get(model.cells, i) ?? 0) == 1 and (List.get(model.solution, i) ?? Bool.False))
    hints = List.count_if(model.history, |move| move == "hint")
    earned = correct * 10 + lines_done(model) * 25 + (if model.won { model.size * model.size } else { 0 })
    owed = mistakes(model) * 15 + hints * 30
    if earned > owed { earned - owed } else { 0 }
}

## ---- views -------------------------------------------------------------------

## True when the player's filled cells in a line already match its clue.
line_done : List(U8), List(U64) -> Bool
line_done = |line, clue| runs(List.map(line, |v| v == 1)) == clue

clue_text : List(U64) -> Str
clue_text = |clue| if List.is_empty(clue) { "0" } else { Str.join_with(List.map(clue, |v| v.to_str()), " ") }

cell_char : U8 -> Str
cell_char = |v| if v == 1 { "#" } else if v == 2 { "x" } else { "." }

view : Model -> Str
view = |model| {
    n = model.size
    row_texts = List.map(model.row_clues, clue_text)
    width = List.fold(row_texts, 1, |acc, t| max_u64(acc, List.len(Str.to_utf8(t))))
    height = List.fold(model.col_clues, 1, |acc, clue| max_u64(acc, List.len(clue)))
    gutter = Str.join_with(List.repeat(" ", width + 4), "")
    clue_lines = List.map(RocList.range(0, height), |line| {
        cells = List.map(model.col_clues, |clue| {
            shown = if List.is_empty(clue) { [0] } else { clue }
            pad = height - List.len(shown)
            if line < pad { "   " } else { RocText.pad_left((List.get(shown, line - pad) ?? 0).to_str(), 3) }
        })
        "${gutter}${Str.join_with(cells, "")}"
    })
    numbers = "${gutter}${Str.join_with(List.map(RocList.range(0, n), |c| RocText.pad_left((c + 1).to_str(), 3)), "")}"
    grid_lines = List.map(RocList.range(0, n), |r| {
        line = List.sublist(model.cells, { start: r * n, len: n })
        clue = List.get(model.row_clues, r) ?? []
        mark = if line_done(line, clue) { " ok" } else { "" }
        cells = Str.join_with(List.map(line, |v| "  ${cell_char(v)}"), "")
        "${RocText.pad_left((r + 1).to_str(), 2)} ${RocText.pad_left(List.get(row_texts, r) ?? "", width)} ${cells}${mark}"
    })
    col_marks = List.map(RocList.range(0, n), |c| if line_done(col_of(model.cells, n, c), List.get(model.col_clues, c) ?? []) { " ok" } else { "   " })
    filled = List.len(List.keep_if(model.cells, |v| v == 1))
    title = if model.won { "NONOGRAM ${n.to_str()}x${n.to_str()} seed=${model.seed.to_str()} - ${model.name}" } else { "NONOGRAM ${n.to_str()}x${n.to_str()} seed=${model.seed.to_str()}" }
    status = if model.won { "SOLVED: you drew a ${model.name} - score ${score(model).to_str()} - next for a bigger picture" } else { "Filled ${filled.to_str()} - moves ${List.len(model.history).to_str()} - score ${score(model).to_str()} - mistakes ${mistakes(model).to_str()} - lines ${lines_done(model).to_str()}/${(2 * n).to_str()}" }
    help = "fill|mark|clear <row> <col>, row <row> <#x.>, undo, hint, next, reset, new <seed> [5|10|15]"
    buttons = "[Undo] [Hint] [Next] [Reset] [New 5] [New 10] [New 15]"
    Str.join_with(List.concat(List.concat(List.concat([title], clue_lines), List.concat([numbers], grid_lines)), ["${gutter}${Str.join_with(col_marks, "")}", status, help, buttons]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## The public projection: clues and the player's own marks. The hidden
## picture, and its name, appear only once the game is won.
records : Model -> Str
records = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("nonogram-picross") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "size", value: RocJson.Number(model.size.to_str()) },
        { key: "row_clues", value: json_clues(model.row_clues) },
        { key: "col_clues", value: json_clues(model.col_clues) },
        { key: "cells", value: RocJson.from_strings(grid_rows(model.cells, model.size)) },
        { key: "moves", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "mistakes", value: RocJson.Number(mistakes(model).to_str()) },
        { key: "picture", value: RocJson.String(if model.won { model.name } else { "" }) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("nonogram-picross") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "outcome", value: RocJson.String(if model.won { "won" } else { "in_progress" }) },
                { key: "score", value: RocJson.Number(score(model).to_str()) },
                { key: "summary", value: RocJson.String("${model.size.to_str()}x${model.size.to_str()} in ${List.len(model.history).to_str()} moves") },
            ]),
        },
    ]),
    "{}",
)

grid_rows : List(U8), U64 -> List(Str)
grid_rows = |cells, n| List.map(RocList.range(0, n), |r| Str.join_with(List.map(List.sublist(cells, { start: r * n, len: n }), cell_char), ""))

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: the seed and size choice fix the deal, and the
## history replays the moves. The cells are kept as a check on the replay.
snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "size_pref", value: RocJson.Number(model.size_pref.to_str()) },
        { key: "history", value: RocJson.from_strings(model.history) },
        { key: "cells", value: RocJson.from_strings(grid_rows(model.cells, model.size)) },
        { key: "won", value: RocJson.Bool(model.won) },
    ]),
    "{}",
)

## Re-deal and replay; any move that does not apply, or a cells or won
## field that disagrees with the replay, restores a fresh seed-zero game.
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        pref = RocJson.get_number_u64_or(doc, "size_pref", 0)
        well_formed = RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed") and RocJson.has_number_u64(doc, "size_pref") and (pref == 0 or pref == 5 or pref == 10 or pref == 15)
        if !well_formed {
            init(0)
        } else {
            base = deal(RocJson.get_number_u64_or(doc, "seed", 0), pref)
            replayed = List.fold(RocJson.get_strings_or(doc, "history", []), { model: base, ok: Bool.True }, |acc, move| {
                next = apply_move(acc.model, move)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            consistent = replayed.ok and RocJson.get_strings_or(doc, "cells", []) == grid_rows(replayed.model.cells, replayed.model.size) and RocJson.get_bool_or(doc, "won", Bool.False) == replayed.model.won
            if consistent { replayed.model } else { init(0) }
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

set_at : List(U8), U64, U8 -> List(U8)
set_at = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

min_u64 = |a, b| if a < b { a } else { b }
max_u64 = |a, b| if a > b { a } else { b }
json_clues : List(List(U64)) -> RocJson
json_clues = |clues| RocJson.Array(List.map(clues, |clue| RocJson.Array(List.map(clue, |v| RocJson.Number(v.to_str())))))

## ---- deterministic test oracle -------------------------------------------------

## The moves that solve a model: one `row` command per row of the picture.
solving_moves : Model -> List(Str)
solving_moves = |model| List.map(RocList.range(0, model.size), |r| {
    pattern = Str.join_with(List.map(row_of_bools(model.solution, model.size, r), |b| if b { "#" } else { "x" }), "")
    "row ${(r + 1).to_str()} ${pattern}"
})

## One `fill` per cell of the picture, in reading order.
fill_moves : Model -> List(Str)
fill_moves = |model| {
    n = model.size
    spots = List.keep_if(RocList.range(0, n * n), |i| List.get(model.solution, i) ?? Bool.False)
    List.map(spots, |i| "fill ${(i / n + 1).to_str()} ${(i % n + 1).to_str()}")
}

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

## Every picture in the bank, under every transform, passes the check.
expect List.all(bank, |p| List.all(RocList.range(0, 8), |t| build(0, 0, t, p).unique))

## Clues that two pictures share fail the check.
expect !(build(0, 0, 0, { name: "twins", rows: ["#....", ".#...", ".....", ".....", "....."] }).unique)

## The line solver.
expect line_solve([3], [0, 0, 0, 0]) == Ok([0, 1, 1, 0])
expect line_solve([1, 1], [0, 0, 0]) == Ok([1, 2, 1])
expect line_solve([], [0, 0, 0]) == Ok([2, 2, 2])
expect line_solve([2], [1, 0, 0, 0, 0]) == Ok([1, 1, 2, 2, 2])
expect line_solve([2], [2, 1, 2, 0]) == Err(Contradiction)
expect line_solve([4], [0, 0, 0]) == Err(Contradiction)
expect runs([Bool.True, Bool.True, Bool.False, Bool.True]) == [2, 1]

## Deal determinism: same seed, same deal; size choice honored.
expect deal(11, 0) == deal(11, 0)
expect init(3) == deal(3, 0)
expect deal(4, 5).size == 5 and deal(4, 10).size == 10 and deal(4, 15).size == 15
expect List.len(List.keep_if(RocList.range(0, 8), |t| deal(t * 4, 5).transform == t)) == 8
expect List.all(RocList.range(0, 20), |s| deal(s, 0).unique)
expect deal(9, 0).cells == List.repeat(0, deal(9, 0).size * deal(9, 0).size)

## Illegal moves leave the state unchanged.
expect {
    g = deal(1, 5)
    List.all(["fill 0 1", "fill 6 1", "fill 1", "mark a b", "clear 1 1", "row 1 ##", "row 1 #####x", "row 1 #?###", "row 9 #####", "dance", "new x", "new 1 7", "reset", "{\"type\":\"pointer\"}"], |bad| update(g, 0, bad) == g)
}
expect {
    g = update(deal(1, 5), 0, "fill 2 3")
    update(g, 0, "fill 2 3") == g and update(g, 0, "FILL 2 3") == g
}

## Moves, pointer toggles and the row command.
expect update(deal(1, 5), 0, "fill 2 3").cells == set_at(List.repeat(0, 25), 7, 1)
expect update(deal(1, 5), 0, "Mark 1 1").history == ["mark 1 1"]
expect {
    g = deal(1, 5)
    a = update(g, 0, Pointer.click("primary", 2, 1))
    b = update(a, 0, Pointer.click("primary", 2, 1))
    c = update(b, 0, Pointer.click("secondary", 2, 1))
    d = update(c, 0, Pointer.click("primary", 2, 1))
    a.history == ["fill 2 3"] and b.cells == g.cells and c.history == ["fill 2 3", "clear 2 3", "mark 2 3"] and (List.get(d.cells, 7) ?? 0) == 1
}
expect update(deal(1, 5), 0, Pointer.click("middle", 0, 0)) == deal(1, 5)
expect update(deal(1, 5), 0, Pointer.click("primary", 5, 0)) == deal(1, 5)
expect update(deal(1, 5), 0, "row 2 #x.#x").cells == List.concat(List.concat(List.repeat(0, 5), [1, 2, 0, 1, 2]), List.repeat(0, 15))

## Win detection, for every size, and no moves after the win.
expect List.all([5, 10, 15], |size| {
    g = deal(8, size)
    done = play(g, solving_moves(g))
    done.won and !(play(g, List.drop_last(fill_moves(g), 1)).won) and update(done, 0, "clear 1 1") == done
})

## Marks are not needed to win: filling exactly the picture wins.
expect play(deal(5, 10), fill_moves(deal(5, 10))).won

## Snapshot and restore round-trip at every step, and a restored game
## finishes the same way.
expect {
    g = deal(13, 10)
    moves = List.concat(["fill 1 1", "mark 2 2", "clear 1 1"], solving_moves(g))
    steps = List.fold(moves, [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    List.all(steps, |s| restore(snapshot(s)) == s)
}
expect {
    g = deal(21, 15)
    half = play(g, List.take_first(solving_moves(g), 7))
    rest = List.drop_first(solving_moves(g), 7)
    play(restore(snapshot(half)), rest) == play(half, rest) and play(half, rest).won
}
expect restore("not json") == init(0)
expect {
    g = update(deal(2, 5), 0, "fill 1 1")
    tampered = Str.join_with(Str.split_on(snapshot(g), "\"won\":false"), "\"won\":true")
    restore(tampered) == init(0)
}
expect restore("{\"version\":1,\"seed\":2,\"size_pref\":5,\"history\":[\"fill 1 1\",\"fill 1 1\"],\"cells\":[],\"won\":false}") == init(0)
expect update(update(deal(2, 5), 0, "fill 1 1"), 0, "reset") == deal(2, 5)
expect update(deal(2, 5), 0, "new 7 15") == deal(7, 15)

## Hidden information: before the win, records hold no picture and no name.
expect {
    g = deal(8, 10)
    moves = fill_moves(g)
    steps = List.fold(List.drop_last(moves, 1), [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    List.all(steps, |s| !(Str.contains(records(s), s.name)) and !(Str.contains(view(s), s.name)) and Str.contains(records(s), "\"picture\":\"\""))
}
expect Str.contains(records(play(deal(8, 10), solving_moves(deal(8, 10)))), "\"outcome\":\"won\"")
expect Str.contains(view(play(deal(8, 10), solving_moves(deal(8, 10)))), "SOLVED: you drew a")
expect Str.contains(view(deal(0, 5)), "NONOGRAM 5x5 seed=0") and Str.contains(view(deal(0, 5)), "[Hint]") and score(deal(0, 5)) == 0
expect {
    g = update(deal(1, 5), 0, "hint")
    g.history == ["hint"] and mistakes(g) == 0 and List.len(List.keep_if(g.cells, |v| v == 1)) == 1 and restore(snapshot(g)) == g and update(g, 0, "undo") == deal(1, 5)
}
expect {
    g = play(deal(8, 5), solving_moves(deal(8, 5)))
    update(g, 0, "next").size == 10 and update(g, 0, "next").seed == 9 and score(g) > 0
}
expect update(deal(1, 5), 0, Pointer.click("primary", 8, 5)).history == ["hint"]
