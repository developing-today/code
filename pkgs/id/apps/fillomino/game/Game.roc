import lib.RocJson
import lib.Pointer
import lib.RocList
import lib.RocText
import primitives.Cohort

## Fillomino: write a number from 1 to 9 in every empty cell so the grid
## splits into regions, where a region is a group of orthogonally connected
## cells holding the same number and its size equals that number. Two
## regions of the same size may not touch, since they would merge into one
## larger region. The given clues stay fixed.
##
## Cells are row-major indices; text commands use 1-based rows and columns.
## The seed picks a puzzle from the bank and one of its eight rotations or
## reflections. Every bank puzzle has exactly one solution with numbers 1 to
## 9 (checked by an exhaustive search when the bank was built, and again by
## the browser test). The game is won when every cell holds a number and
## every region has the right size.
##
## Score starts at 500, gains 10 per settled cell and 250 for solving, and
## loses 1 per move and 25 per hint. A hint is derived from the board alone
## (never from the stored solution): it names a doomed region, a cell that
## is forced because a growing region has only one empty neighbour, or the
## growing region with the fewest ways to grow. `next` deals a fresh,
## one-size-larger puzzle (capped at 7x7) after a win or after `give up`.
##
## Every move is a pure transition. An illegal move (out of range,
## malformed, a clue cell, a cell already holding that value, or any move
## after the win or after giving up) returns the state unchanged. Hints and
## giving up are recorded in the history (`hint` / `giveup`), so the
## version-1 snapshot format is unchanged and legacy snapshots restore
## exactly as before.

Model : {
    seed : U64,
    size_pref : U64,
    transform : U64,
    size : U64,
    clues : List(U64),
    cells : List(U64),
    history : List(Str),
    won : Bool,
    hints : U64,
    hint : Str,
    gave_up : Bool,
    difficulty : Str,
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

## One row-major string per puzzle, in the original seed order. Dots
## are empty cells. The exhaustive solution fixtures live with the tests.
bank : List(Str)
bank = [
    "1......4...1.52..4.4.62..",
    "1.....45....32...46......",
    ".5.....6..43......4423.1.",
    "..31..1..6....215..1..43.......2.5.2",
    "..2.5.....4.15...1............534.51",
    "..45...41..53..5..5.41.3....3...5..5",
    "4..3.3..43.4.346...3....55.214...525..221.......4",
    "1.2......4.334.21.....3415.....5.43.3..5..2..52..",
]

init : U64 -> Model
init = |seed| deal(seed, 0)

## Filtered pools are contiguous in the bank. The quotient picks the
## transform, so each pool still cycles through all eight orientations.
pool : U64 -> { first : U64, count : U64, pref : U64 }
pool = |pref|
    if pref == 5 { { first: 0, count: 3, pref } } else if pref == 6 { { first: 3, count: 3, pref } } else if pref == 7 { { first: 6, count: 2, pref } } else { { first: 0, count: List.len(bank), pref: 0 } }

deal : U64, U64 -> Model
deal = |seed, pref| {
    choices = pool(pref)
    puzzle = List.get(bank, choices.first + (seed % choices.count)) ?? ""
    transform = (seed / choices.count) % 8
    len = List.len(Str.to_utf8(puzzle))
    n = if len == 25 { 5 } else if len == 36 { 6 } else { 7 }
    {
        seed,
        size_pref: choices.pref,
        transform,
        size: n,
        clues: digit_grid(puzzle, n, transform),
        cells: List.repeat(0, n * n),
        history: [],
        won: Bool.False,
        hints: 0,
        hint: "",
        gave_up: Bool.False,
        difficulty: "normal",
    }
}

## One of the eight rotations and reflections of a square digit grid; any
## byte that is not 1 to 9 reads as 0.
digit_grid : Str, U64, U64 -> List(U64)
digit_grid = |rows, n, t| {
    bytes = Str.to_utf8(rows)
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
        digit_value(List.get(bytes, src.r * n + src.c) ?? 46)
    })
}

digit_value : U8 -> U64
digit_value = |byte| if byte >= 49 and byte <= 57 { (byte - 48).to_u64() } else { 0 }

## ---- regions -----------------------------------------------------------------

neighbors : U64, U64 -> List(U64)
neighbors = |n, i| {
    r = i / n
    c = i % n
    up = if r > 0 { [i - n] } else { [] }
    down = if r + 1 < n { [i + n] } else { [] }
    left = if c > 0 { [i - 1] } else { [] }
    right = if c + 1 < n { [i + 1] } else { [] }
    List.concat(List.concat(up, down), List.concat(left, right))
}

value_at : List(U64), U64 -> U64
value_at = |grid, i| List.get(grid, i) ?? 0

## The cells connected to the cells in `seen` through equal values.
flood : U64, List(U64), List(U64), List(U64) -> List(U64)
flood = |n, grid, todo, seen| match List.last(todo) {
    Ok(i) => {
        rest = List.drop_last(todo, 1)
        v = value_at(grid, i)
        fresh = List.keep_if(neighbors(n, i), |j| value_at(grid, j) == v and !(List.contains(seen, j)))
        flood(n, grid, List.concat(rest, fresh), List.concat(seen, fresh))
    }
    Err(_) => seen
}

region_of : U64, List(U64), U64 -> List(U64)
region_of = |n, grid, i| flood(n, grid, [i], [i])

## The clues with the player's numbers written in.
merged : Model -> List(U64)
merged = |model| List.map_with_index(model.clues, |clue, i| if clue > 0 { clue } else { value_at(model.cells, i) })

## Every cell holds a number and every region has exactly that many cells.
solved : U64, List(U64) -> Bool
solved = |n, grid| List.all(RocList.range(0, n * n), |i| {
    v = value_at(grid, i)
    v > 0 and List.len(region_of(n, grid, i)) == v
})

## Cells in regions that are already the right size.
settled : Model -> U64
settled = |model| {
    grid = merged(model)
    List.len(List.keep_if(RocList.range(0, model.size * model.size), |i| {
        v = value_at(grid, i)
        v > 0 and List.len(region_of(model.size, grid, i)) == v
    }))
}

## Cells in regions that can never be completed by filling empty cells
## alone: already larger than their number, or smaller with no empty
## neighbour to grow into. At least one filled cell in or around such a
## region must change, so the view marks them instead of leaving the
## player to count every region by hand.
conflict_cells : Model -> List(U64)
conflict_cells = |model| {
    grid = merged(model)
    List.keep_if(RocList.range(0, model.size * model.size), |i| {
        v = value_at(grid, i)
        region = region_of(model.size, grid, i)
        sealed = List.all(region, |j| List.all(neighbors(model.size, j), |k| value_at(grid, k) != 0))
        v > 0 and (List.len(region) > v or (List.len(region) < v and sealed))
    })
}

## Real board moves; `hint` and `giveup` history entries are not moves.
move_count : Model -> U64
move_count = |model| List.len(List.keep_if(model.history, |entry| entry != "hint" and entry != "giveup"))

sat_sub : U64, U64 -> U64
sat_sub = |a, b| if a > b { a - b } else { 0 }

## 500 to start, +10 per settled cell, +250 for solving, -1 per move,
## -25 per hint, never below zero.
score : Model -> U64
score = |model| {
    earned = 500 + settled(model) * 10 + (if model.won { 250 } else { 0 })
    sat_sub(earned, move_count(model) + model.hints * 25)
}

coord_text : U64, U64 -> Str
coord_text = |n, i| "row ${(i / n + 1).to_str()} col ${(i % n + 1).to_str()}"

## The distinct empty cells a region could grow into.
empty_neighbors : U64, List(U64), List(U64) -> List(U64)
empty_neighbors = |n, grid, region|
    List.fold(region, [], |acc, j|
        List.fold(neighbors(n, j), acc, |acc2, k|
            if value_at(grid, k) == 0 and !(List.contains(acc2, k)) { List.append(acc2, k) } else { acc2 }))

## One representative cell per filled region: its smallest index.
region_starts : U64, List(U64) -> List(U64)
region_starts = |n, grid|
    List.keep_if(RocList.range(0, n * n), |i|
        value_at(grid, i) > 0 and List.all(region_of(n, grid, i), |j| j >= i))

## A hint derived from the board alone, never from the stored solution:
## first a doomed region, then a forced cell (a region that must grow but
## has exactly one empty neighbour, so that neighbour must take its
## number), then the growing region with the fewest ways to grow, and
## finally, when every filled region is settled, a fresh start with the
## numbers neighbouring settled regions rule out. Empty when the game is
## already won or given up.
hint_text : Model -> Str
hint_text = |model| {
    n = model.size
    grid = merged(model)
    conflicts = conflict_cells(model)
    if model.won or model.gave_up {
        ""
    } else if !(List.is_empty(conflicts)) {
        i = List.get(conflicts, 0) ?? 0
        v = value_at(grid, i)
        k = List.len(region_of(n, grid, i))
        spot = coord_text(n, i)
        if k > v {
            "the ${v.to_str()} region at ${spot} already has ${k.to_str()} cells, more than its number - clear or renumber part of it (marked !${v.to_str()}!)"
        } else {
            "the ${v.to_str()} region at ${spot} has only ${k.to_str()} cell(s) and no empty neighbour to grow into - change a surrounding number to open a path"
        }
    } else {
        starts = region_starts(n, grid)
        growing = List.keep_if(starts, |i| List.len(region_of(n, grid, i)) < value_at(grid, i))
        forced = List.find_first(growing, |i| List.len(empty_neighbors(n, grid, region_of(n, grid, i))) == 1)
        match forced {
            Ok(i) => {
                v = value_at(grid, i)
                cell = List.get(empty_neighbors(n, grid, region_of(n, grid, i)), 0) ?? i
                "${coord_text(n, cell)} must be ${v.to_str()}: the ${v.to_str()} region at ${coord_text(n, i)} still has to grow and that is its only empty neighbour"
            }
            Err(_) =>
                if !(List.is_empty(growing)) {
                    spots_of = |i| List.len(empty_neighbors(n, grid, region_of(n, grid, i)))
                    i = List.fold(growing, List.get(growing, 0) ?? 0, |best, cand| if spots_of(cand) < spots_of(best) { cand } else { best })
                    v = value_at(grid, i)
                    need = v - List.len(region_of(n, grid, i))
                    spots = empty_neighbors(n, grid, region_of(n, grid, i))
                    first_spot = coord_text(n, List.get(spots, 0) ?? i)
                    "focus on the ${v.to_str()} region at ${coord_text(n, i)}: it needs ${need.to_str()} more cell(s) and can grow only through ${List.len(spots).to_str()} empty neighbour(s), e.g. ${first_spot}"
                } else {
                    empties = List.keep_if(RocList.range(0, n * n), |i| value_at(grid, i) == 0)
                    e = List.get(empties, 0) ?? 0
                    ruled_out = List.fold(neighbors(n, e), [], |acc, j| {
                        v = value_at(grid, j)
                        if v > 0 and !(List.contains(acc, v)) { List.append(acc, v) } else { acc }
                    })
                    ruled_text = if List.is_empty(ruled_out) { "none" } else { Str.join_with(List.map(ruled_out, |v| v.to_str()), ", ") }
                    "every filled region is settled, so start a new region at ${coord_text(n, e)}; neighbouring settled regions rule out: ${ruled_text} - pick a size with room to grow"
                }
        }
    }
}

## ---- moves -------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = RocText.lowercase(List.get(args, 0) ?? "")
    if command == "undo" and List.len(args) == 1 {
        undo(model)
    } else if (command == "reset" or command == "restart") and List.len(args) == 1 {
        if List.is_empty(model.history) { model } else { deal(model.seed, model.size_pref) }
    } else if command == "hint" and List.len(args) == 1 {
        apply_move(model, "hint")
    } else if (command == "giveup" and List.len(args) == 1) or (command == "give" and List.len(args) == 2 and RocText.lowercase(List.get(args, 1) ?? "") == "up") {
        apply_move(model, "giveup")
    } else if command == "next" and List.len(args) == 1 {
        next_game(model)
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

## Take back the last entry by re-dealing and replaying the rest of the
## history; a no-op when nothing has been played. Works after a win or
## giving up too, so a finished grid can be stepped back instead of only
## reset (undoing a hint also refunds its 25 points).
undo : Model -> Model
undo = |model|
    if List.is_empty(model.history) {
        model
    } else {
        play(deal(model.seed, model.size_pref), List.drop_last(model.history, 1))
    }

new_game : Model, Str, Str -> Model
new_game = |model, seed_text, size_text| match U64.from_str(seed_text) {
    Ok(seed) => match U64.from_str(size_text) {
        Ok(pref) => if pref == 0 or pref == 5 or pref == 6 or pref == 7 { deal(seed, pref) } else { model }
        Err(_) => model
    }
    Err(_) => model
}

## After a win or giving up, deal the next puzzle: the following seed at
## one size larger, capped at 7x7, so a run escalates 5 -> 6 -> 7 -> 7.
## Before the game ends `next` is a no-op; `new <seed> [size]` remains the
## way to pick a deal directly.
next_game : Model -> Model
next_game = |model|
    if model.won or model.gave_up {
        deal(model.seed + 1, if model.size < 7 { model.size + 1 } else { 7 })
    } else {
        model
    }

## Apply one canonical move and record it, or return the model unchanged.
## `hint` (25 points, recorded so snapshots replay it) and `giveup` are
## history entries too; a hint already on screen is not charged again, and
## any real move clears it.
apply_move : Model, Str -> Model
apply_move = |model, move| {
    if move == "hint" {
        if model.won or model.gave_up or model.hint != "" {
            model
        } else {
            { ..model, hints: model.hints + 1, hint: hint_text(model), history: List.append(model.history, move) }
        }
    } else if move == "giveup" {
        if model.won or model.gave_up {
            model
        } else {
            { ..model, gave_up: Bool.True, hint: "", history: List.append(model.history, move) }
        }
    } else if model.won or model.gave_up {
        model
    } else {
        match next_cells(model, move) {
            Ok(cells) => {
                if cells == model.cells {
                    model
                } else {
                    next = { ..model, cells, hint: "", history: List.append(model.history, move) }
                    { ..next, won: solved(model.size, merged(next)) }
                }
            }
            Err(_) => model
        }
    }
}

next_cells : Model, Str -> Try(List(U64), [Illegal])
next_cells = |model, move| {
    args = Str.split_on(move, " ")
    command = List.get(args, 0) ?? ""
    n = model.size
    if (List.len(args) == 4 and command == "set") or (List.len(args) == 3 and command == "clear") {
        r = coord(List.get(args, 1) ?? "", n)
        c = coord(List.get(args, 2) ?? "", n)
        v = if command == "set" { number_arg(List.get(args, 3) ?? "") } else { 0 }
        if r >= n or c >= n or v > 9 or value_at(model.clues, r * n + c) > 0 {
            Err(Illegal)
        } else {
            Ok(RocList.replace_at(model.cells, r * n + c, v))
        }
    } else if List.len(args) == 3 and command == "row" {
        r = coord(List.get(args, 1) ?? "", n)
        pattern = Str.to_utf8(List.get(args, 2) ?? "")
        if r >= n or List.len(pattern) != n {
            Err(Illegal)
        } else {
            line = List.map(pattern, digit_value)
            clue_line = List.sublist(model.clues, { start: r * n, len: n })
            fits = List.all(RocList.range(0, n), |c| {
                byte = List.get(pattern, c) ?? 0
                clue = value_at(clue_line, c)
                (byte == 46 or digit_value(byte) > 0) and (clue == 0 or byte == 46 or digit_value(byte) == clue)
            })
            if !fits {
                Err(Illegal)
            } else {
                kept = List.map_with_index(line, |v, c| if value_at(clue_line, c) > 0 { 0 } else { v })
                Ok(List.concat(List.concat(List.take_first(model.cells, r * n), kept), List.drop_first(model.cells, (r + 1) * n)))
            }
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

## A number from 1 to 9, or 10 when invalid.
number_arg : Str -> U64
number_arg = |text| match U64.from_str(text) {
    Ok(v) => if v >= 1 and v <= 9 { v } else { 10 }
    Err(_) => 10
}

## A primary click counts a cell up (empty, 1, 2, ... 9, empty) and a
## secondary click counts it down; x is the column and y the row, both
## 0-based. Clue cells ignore clicks.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        tap = Pointer.read(event)
        button = tap.button
        valid = tap.release and tap.is_click and (button == "primary" or button == "secondary")
        x = tap.x
        y = tap.y
        if !valid or x >= model.size or y >= model.size {
            model
        } else {
            current = value_at(model.cells, y * model.size + x)
            next = if button == "primary" { (current + 1) % 10 } else { (current + 9) % 10 }
            spot = "${(y + 1).to_str()} ${(x + 1).to_str()}"
            apply_move(model, if next == 0 { "clear ${spot}" } else { "set ${spot} ${next.to_str()}" })
        }
    }
    Err(_) => model
}

## ---- views -------------------------------------------------------------------

## Clues show in parentheses, entries plainly, empty cells as dots. Borders
## are drawn between cells whose numbers differ, so finished regions show
## as outlined shapes.
view : Model -> Str
view = |model| {
    n = model.size
    grid = merged(model)
    edge_h = |r, c| {
        if r == 0 or r == n {
            "---"
        } else {
            above = value_at(grid, (r - 1) * n + c)
            if above == 0 or above != value_at(grid, r * n + c) { "---" } else { "   " }
        }
    }
    edge_v = |r, c| {
        if c == 0 or c == n {
            "|"
        } else {
            left = value_at(grid, r * n + c - 1)
            if left == 0 or left != value_at(grid, r * n + c) { "|" } else { " " }
        }
    }
    conflicts = conflict_cells(model)
    face = |i| {
        clue = value_at(model.clues, i)
        v = value_at(model.cells, i)
        shown = if clue > 0 { clue } else { v }
        if List.contains(conflicts, i) { "!${shown.to_str()}!" } else if clue > 0 { "(${clue.to_str()})" } else if v > 0 { " ${v.to_str()} " } else { " . " }
    }
    numbers = "   ${Str.join_with(List.map(RocList.range(0, n), |c| "  ${(c + 1).to_str()} "), "")}"
    border = |r| "   ${Str.join_with(List.map(RocList.range(0, n), |c| "+${edge_h(r, c)}"), "")}+"
    row_line = |r| "${RocText.pad_left((r + 1).to_str(), 2)} ${Str.join_with(List.map(RocList.range(0, n), |c| "${edge_v(r, c)}${face(r * n + c)}"), "")}${edge_v(r, n)}"
    lines = List.fold(RocList.range(0, n), [], |acc, r| List.concat(acc, [border(r), row_line(r)]))
    filled = List.len(List.keep_if(grid, |v| v > 0))
    title = "FILLOMINO ${n.to_str()}x${n.to_str()} seed=${model.seed.to_str()}"
    goal = "Goal: fill every cell so each region has exactly as many cells as its number. Score: ${score(model).to_str()} pts (500 start, +10/settled cell, +250 solve, -1/move, -25/hint; hints used ${model.hints.to_str()})"
    status = if model.won { "SOLVED: every region has its size" } else if model.gave_up { "GAVE UP after ${move_count(model).to_str()} moves - score ${score(model).to_str()}" } else { "Filled ${filled.to_str()}/${(n * n).to_str()} - settled ${settled(model).to_str()} - conflicts ${List.len(conflicts).to_str()} - moves ${move_count(model).to_str()}" }
    feedback =
        if model.won {
            ["Solved in ${move_count(model).to_str()} moves with ${model.hints.to_str()} hint(s) - [Next] deals a bigger puzzle"]
        } else if model.gave_up {
            ["No shame: [Next] deals a fresh puzzle, [Undo] takes back giving up, [Reset] retries this deal"]
        } else if !(List.is_empty(conflicts)) {
            ["DANGER: ${List.len(conflicts).to_str()} cell(s) in a doomed region (marked !n!) - it is already too big, or too small and sealed in; undo, or clear/renumber a cell in or around it"]
        } else {
            []
        }
    hint_line = if model.hint != "" { ["HINT (-25 pts): ${model.hint}"] } else { [] }
    help = "set <row> <col> <1-9>, clear <row> <col>, row <row> <digits or .>, hint, undo, reset/restart, give up, next (after solving or giving up), new <seed> [5|6|7]"
    buttons = if model.won or model.gave_up { "[Next] [Undo] [Reset]" } else { "[Hint] [Undo] [Reset] [Give Up]" }
    tail = List.concat(List.concat([border(n), status], feedback), List.concat(hint_line, [help, buttons]))
    Str.join_with(List.concat(List.concat([title, goal, numbers], lines), tail), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

grid_text : List(U64), U64 -> List(Str)
grid_text = |grid, n| List.map(RocList.range(0, n), |r| Str.join_with(List.map(List.sublist(grid, { start: r * n, len: n }), |v| if v > 0 { v.to_str() } else { "." }), ""))

## Fixed schemas need only numbers, booleans and arrays of quoted text.
## Use the platform's escaping for every history item, including replay.
json_strings : List(Str) -> Str
json_strings = |items| "[${Str.join_with(List.map(items, RocJson.quote), ",")}]"

json_bool : Bool -> Str
json_bool = |flag| if flag { "true" } else { "false" }

## The public projection shows clues and player entries only.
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
id_raw_records = |model| {
    n = model.size.to_str()
    moves = move_count(model).to_str()
    hints = model.hints.to_str()
    points = score(model).to_str()
    outcome = if model.won { "won" } else { "in_progress" }
    summary = "${n}x${n} in ${moves} moves, ${hints} hints, score ${points}"
    Str.join_with([
        "{\"app_id\":\"fillomino\",\"seed\":${model.seed.to_str()},\"size\":${n}",
        "\"clues\":${json_strings(grid_text(model.clues, model.size))}",
        "\"cells\":${json_strings(grid_text(model.cells, model.size))}",
        "\"settled\":${settled(model).to_str()},\"conflicts\":${List.len(conflict_cells(model)).to_str()}",
        "\"moves\":${moves},\"hints\":${hints},\"score\":${points}",
        "\"gave_up\":${json_bool(model.gave_up)},\"won\":${json_bool(model.won)}",
        "\"app_result\":{\"app_id\":\"fillomino\",\"result_kind\":\"completion\",\"players\":[\"player\"]",
        "\"outcome\":\"${outcome}\",\"summary\":${RocJson.quote(summary)}}}",
    ], ",")
}

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: the seed and size choice fix the deal, and the
## history replays the moves (including `hint` and `giveup` entries, which
## re-derive the hint text, hint count and gave-up flag). The cells are
## kept as a check on the replay. The version-1 format itself is unchanged,
## so snapshots written before hints existed restore exactly as before.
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
id_raw_snapshot = |model| {
    text = Str.join_with([
        "{\"version\":1,\"seed\":${model.seed.to_str()},\"size_pref\":${model.size_pref.to_str()}",
        "\"history\":${json_strings(model.history)}",
        "\"cells\":${json_strings(grid_text(model.cells, model.size))}",
        "\"won\":${json_bool(model.won)}}",
    ], ",")
    if List.len(Str.to_utf8(text)) > RocJson.max_output_bytes { "{}" } else { text }
}

## Re-deal and replay; any move that does not apply, or a cells or won
## field that disagrees with the replay, restores a fresh seed-zero game.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        pref = RocJson.get_number_u64_or(doc, "size_pref", 0)
        well_formed = RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed") and RocJson.has_number_u64(doc, "size_pref") and (pref == 0 or pref == 5 or pref == 6 or pref == 7)
        if !well_formed {
            init(0)
        } else {
            base = deal(RocJson.get_number_u64_or(doc, "seed", 0), pref)
            replayed = List.fold(RocJson.get_strings_or(doc, "history", []), { model: base, ok: Bool.True }, |acc, move| {
                next = apply_move(acc.model, move)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            m = replayed.model
            consistent = replayed.ok and RocJson.get_strings_or(doc, "cells", []) == grid_text(m.cells, m.size) and RocJson.get_bool_or(doc, "won", Bool.False) == m.won
            if consistent { m } else { init(0) }
        }
    }
    Err(_) => init(0)
}

## ---- deterministic test oracle -------------------------------------------------

## One solution per puzzle, used only by the test oracle.
solutions : List(Str)
solutions = [
    "1445564452615526644466224",
    "1445544555333224446646666",
    "4555544665436642364423614",
    "333155166655662153612443555443225522",
    "322554335544152541552455533455534451",
    "444522341555334522554133554435515555",
    "4133433443444346663316665532144555254422145555444",
    "1422444444333422155553341544344544323455532335223",
]

solution_for : Model -> List(U64)
solution_for = |model| {
    choices = pool(model.size_pref)
    answer = List.get(solutions, choices.first + (model.seed % choices.count)) ?? ""
    digit_grid(answer, model.size, model.transform)
}

## One `row` command per row of the solution.
solving_moves : Model -> List(Str)
solving_moves = |model| List.map_with_index(grid_text(solution_for(model), model.size), |text, r| "row ${(r + 1).to_str()} ${text}")

## One `set` per empty cell of the solution, in reading order.
set_moves : Model -> List(Str)
set_moves = |model| {
    n = model.size
    solution = solution_for(model)
    spots = List.keep_if(RocList.range(0, n * n), |i| value_at(model.clues, i) == 0)
    List.map(spots, |i| "set ${(i / n + 1).to_str()} ${(i % n + 1).to_str()} ${value_at(solution, i).to_str()}")
}

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

## Compare the contiguous pools to the original filter by size, for
## every seed in a full cycle of all eight rotations and reflections.
expect List.all([0, 5, 6, 7], |pref| {
    eligible = List.keep_if(bank, |p| pref == 0 or List.len(Str.to_utf8(p)) == pref * pref)
    count = List.len(eligible)
    count > 0 and List.all(RocList.range(0, count * 8), |seed| {
        g = deal(seed, pref)
        p = List.get(eligible, seed % count) ?? ""
        n = g.size
        sol = solution_for(g)
        g.size_pref == pref and g.transform == seed / count
            and List.len(Str.to_utf8(p)) == n * n
            and g.clues == digit_grid(p, n, seed / count)
            and solved(n, sol) and !(solved(n, g.clues))
            and List.all(RocList.range(0, n * n), |i| value_at(g.clues, i) == 0 or value_at(g.clues, i) == value_at(sol, i))
    })
})
expect deal(41, 8) == init(41)
expect digit_value(0) == 0 and digit_value(49) == 1 and digit_value(57) == 9 and digit_value(58) == 0 and digit_value(255) == 0

## Preserve platform string escaping and the bounded snapshot fallback.
expect {
    items = ["set 1 2 4", "a\"b\\c\n", "hint", "giveup"]
    json_strings(items) == RocJson.encode_or(RocJson.from_strings(items), "{}")
}
expect {
    g = init(0)
    snapshot({ ..g, history: List.repeat("giveup", 7500) }) == "{}"
}

## Regions and the solved check; two touching 1s merge into a region of 2.
expect region_of(3, [1, 2, 2, 3, 3, 3, 4, 4, 4], 1) == [1, 2]
expect List.len(region_of(3, [3, 3, 3, 3, 3, 3, 1, 1, 1], 0)) == 6
expect solved(2, [1, 2, 3, 2]) == Bool.False
expect solved(2, [2, 2, 1, 3]) == Bool.False
expect solved(3, [1, 2, 2, 3, 3, 3, 1, 2, 2])
expect !(solved(3, [1, 2, 2, 3, 3, 3, 1, 1, 2]))
expect digit_value(55) == 7 and digit_value(46) == 0 and digit_value(48) == 0

## Deal determinism: same seed, same deal; size choice honored.
expect deal(11, 0) == deal(11, 0)
expect init(3) == deal(3, 0)
expect deal(4, 5).size == 5 and deal(4, 6).size == 6 and deal(4, 7).size == 7
expect List.len(List.keep_if(RocList.range(0, 8), |t| deal(t * 3, 5).transform == t)) == 8
expect deal(9, 0).cells == List.repeat(0, deal(9, 0).size * deal(9, 0).size)

## Illegal moves leave the state unchanged.
expect {
    g = deal(0, 5)
    List.all(["set 0 1 1", "set 6 1 1", "set 1 2 0", "set 1 2 10", "set 1 2 x", "set 1 1 3", "clear 1 2", "clear 1 1", "row 1 1....x", "row 1 2....", "row 1 1...", "row 9 1....", "dance", "new x", "new 1 8", "reset", "{\"type\":\"pointer\"}"], |bad| update(g, 0, bad) == g)
}
expect {
    g = update(deal(0, 5), 0, "set 1 2 4")
    update(g, 0, "set 1 2 4") == g and update(g, 0, "SET 1 2 4") == g
}

## Moves, the row command and pointer counting.
expect update(deal(0, 5), 0, "set 1 2 4").cells == RocList.replace_at(List.repeat(0, 25), 1, 4)
expect update(deal(0, 5), 0, "row 1 14455").cells == List.concat([0, 4, 4, 5, 5], List.repeat(0, 20))
expect update(deal(0, 5), 0, "row 1 .4.5.").cells == List.concat([0, 4, 0, 5, 0], List.repeat(0, 20))
expect {
    g = deal(0, 5)
    a = update(g, 0, Pointer.click("primary", 1, 0))
    b = update(a, 0, Pointer.click("primary", 1, 0))
    c = update(b, 0, Pointer.click("secondary", 1, 0))
    d = update(c, 0, Pointer.click("secondary", 1, 0))
    e = update(d, 0, Pointer.click("secondary", 1, 0))
    a.history == ["set 1 2 1"] and value_at(b.cells, 1) == 2 and c.cells == a.cells and d.cells == g.cells and List.last(e.history) == Ok("set 1 2 9")
}
expect update(deal(0, 5), 0, Pointer.click("primary", 0, 0)) == deal(0, 5)
expect update(deal(0, 5), 0, Pointer.click("middle", 1, 0)) == deal(0, 5)
expect update(deal(0, 5), 0, Pointer.click("primary", 5, 0)) == deal(0, 5)

## Win detection, for every size, and no moves after the win.
expect List.all([5, 6, 7], |size| {
    g = deal(8, size)
    done = play(g, solving_moves(g))
    done.won and !(play(g, List.drop_last(set_moves(g), 1)).won) and update(done, 0, "clear 1 1") == done and play(g, set_moves(g)).won
})

## A full grid with a region of the wrong size is not a win.
expect {
    g = deal(0, 5)
    wrong = play(g, ["row 1 14455", "row 2 64452", "row 3 61552", "row 4 66444", "row 5 66244"])
    !(wrong.won) and List.len(List.keep_if(merged(wrong), |v| v == 0)) == 0
}

## Snapshot and restore round-trip at every step, and a restored game
## finishes the same way.
expect {
    g = deal(13, 6)
    moves = List.concat(["set 1 1 3", "clear 1 1"], set_moves(g))
    steps = List.fold(moves, [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    List.all(steps, |s| restore(snapshot(s)) == s) and (List.last(steps) ?? g).won
}
expect {
    g = deal(21, 7)
    half = play(g, List.take_first(solving_moves(g), 3))
    rest = List.drop_first(solving_moves(g), 3)
    play(restore(snapshot(half)), rest) == play(half, rest) and play(half, rest).won
}
expect restore("not json") == init(0)
expect {
    g = update(deal(2, 5), 0, "set 1 2 4")
    tampered = Str.join_with(Str.split_on(snapshot(g), "\"won\":false"), "\"won\":true")
    restore(tampered) == init(0)
}
expect update(update(deal(2, 5), 0, "set 1 2 4"), 0, "reset") == deal(2, 5)
expect update(deal(2, 5), 0, "new 7 7") == deal(7, 7)

## Hidden information: the records show the clues and the player's numbers,
## never the solution.
expect {
    g = deal(8, 6)
    steps = List.fold(List.drop_last(set_moves(g), 1), [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    List.all(steps, |s| !(Str.contains(records(s), "solution")) and Str.contains(records(s), RocJson.encode_or(RocJson.from_strings(grid_text(s.cells, 6)), "{}")) and Str.contains(records(s), "\"won\":false"))
}
expect Str.contains(records(play(deal(8, 6), solving_moves(deal(8, 6)))), "\"outcome\":\"won\"")
expect Str.contains(view(play(deal(8, 6), solving_moves(deal(8, 6)))), "SOLVED: every region")
expect Str.contains(view(deal(0, 5)), "FILLOMINO 5x5 seed=0")

# Oversize regions are flagged as conflicts in the view and records; a
# fresh deal has none, and undo takes the last move back.
expect {
    g = play(deal(0, 5), ["set 1 2 2", "set 1 3 2", "set 1 4 2"])
    conflict_cells(g) == [1, 2, 3] and conflict_cells(deal(0, 5)) == []
        and Str.contains(view(g), "!2!") and Str.contains(records(g), "\"conflicts\":3")
        and update(g, 0, "undo").cells == play(deal(0, 5), ["set 1 2 2", "set 1 3 2"]).cells
        and update(deal(0, 5), 0, "undo") == deal(0, 5)
}

# Hints cost 25 points, name a genuinely forced cell (the 2 at row 3 col 5
# can only grow into row 2 col 5), are not charged twice while on screen,
# clear on the next move, and replay through snapshot/restore and undo.
expect {
    g = deal(0, 5)
    h = update(g, 0, "hint")
    h.hints == 1 and h.cells == g.cells and Str.contains(h.hint, "row 2 col 5 must be 2")
        and score(h) == score(g) - 25 and update(h, 0, "hint") == h
        and Str.contains(view(h), "HINT (-25 pts):") and restore(snapshot(h)) == h
        and update(h, 0, "undo") == g
        and update(update(h, 0, "set 2 5 2"), 0, "hint").hints == 2
        and update(h, 0, "set 2 5 2").hint == ""
}

# A hint on a doomed board points at the conflict instead of a new cell,
# and the view carries the DANGER line; a fresh board has the goal/score
# line and the declared button row, and no DANGER.
expect {
    g = play(deal(0, 5), ["set 1 2 2", "set 1 3 2", "set 1 4 2"])
    h = update(g, 0, "hint")
    Str.contains(h.hint, "already has 3 cells") and score(h) == score(g) - 25
        and Str.contains(view(g), "DANGER: 3 cell(s)")
        and !(Str.contains(view(deal(0, 5)), "DANGER"))
        and Str.contains(view(deal(0, 5)), "Goal: fill every cell")
        and Str.contains(view(deal(0, 5)), "Score:")
        and Str.contains(view(deal(0, 5)), "[Hint] [Undo] [Reset] [Give Up]")
}

# Score: 500 start + 10 per settled cell + 250 solve - 1 per move, so a
# clean five-row solve of a 5x5 scores 995; records carry score and hints.
expect {
    done = play(deal(0, 5), solving_moves(deal(0, 5)))
    done.won and score(done) == 995 and move_count(done) == 5
        and Str.contains(records(done), "\"score\":995")
        and Str.contains(records(update(deal(0, 5), 0, "hint")), "\"hints\":1")
        and Str.contains(view(done), "[Next] [Undo] [Reset]")
}

# `next` only deals after the game ends, escalating 5 -> 6 -> 7 -> 7 with
# the following seed and a clean board.
expect {
    done5 = play(deal(0, 5), solving_moves(deal(0, 5)))
    nxt = update(done5, 0, "next")
    done7 = play(deal(8, 7), solving_moves(deal(8, 7)))
    nxt7 = update(done7, 0, "next")
    update(deal(0, 5), 0, "next") == deal(0, 5)
        and update(update(deal(0, 5), 0, "set 1 2 4"), 0, "next") == update(deal(0, 5), 0, "set 1 2 4")
        and nxt.seed == 1 and nxt.size == 6 and !(nxt.won) and nxt.history == []
        and nxt.cells == List.repeat(0, 36) and nxt.hints == 0
        and nxt7.seed == 9 and nxt7.size == 7 and !(nxt7.won)
}

# Giving up ends the game: moves and hints stop, `next` deals afresh,
# undo takes it back, and the state round-trips through a snapshot.
expect {
    g = update(deal(0, 5), 0, "set 1 2 4")
    gu = update(g, 0, "give up")
    gu.gave_up and update(gu, 0, "set 1 3 4") == gu and update(gu, 0, "hint") == gu
        and update(gu, 0, "giveup") == gu and update(gu, 0, "undo") == g
        and restore(snapshot(gu)) == gu
        and update(gu, 0, "next").size == 6 and update(gu, 0, "next").seed == 1
        and Str.contains(view(gu), "GAVE UP") and Str.contains(view(gu), "[Next]")
        and Str.contains(records(gu), "\"gave_up\":true")
}

# `restart` is `reset`: same seed and size choice re-dealt, no-op fresh.
expect {
    g = play(deal(2, 5), ["set 1 2 4", "hint"])
    update(g, 0, "restart") == deal(2, 5) and update(deal(2, 5), 0, "restart") == deal(2, 5)
}

# A legacy version-1 snapshot (written before hints existed) restores to
# exactly the state its moves produce.
expect restore("{\"version\":1,\"seed\":0,\"size_pref\":5,\"history\":[\"set 1 2 4\"],\"cells\":[\".4...\",\".....\",\".....\",\".....\",\".....\"],\"won\":false}") == update(deal(0, 5), 0, "set 1 2 4")

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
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
