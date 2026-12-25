import lib.RocJson
import lib.Pointer
import rng.Rng
import lib.RocList
import midway.HistorySave

# Kuromasu: a seeded 7x7 grid. The seed scatters shaded cells that never touch
# and keep the white cells connected, then numbers a few white cells with how
# many white cells they see along their row and column, themselves included.
# A bounded search adds numbers until the shading is the only answer, or adds
# one more whenever the search runs out of budget. The player shades cells and
# wins when every number sees its count, no two shaded cells touch and the
# white cells are one piece. Arcade scoring runs off the public grid only:
# shaded cells earn, touching pairs, numbers off their count and hints cost,
# and solving pays a bonus graded S/A/B/C by hints spent. A hint shades the
# first cell that should be shaded, or clears the first wrongly shaded one;
# next deals a fresh puzzle, but only once the current one is solved.

Undo : { cell : U64, mark : U8 }

Command : [
    Reset,
    NewPuzzle,
    NextPuzzle,
    Hint,
    Mark(U64, U8),
    Cycle(U64),
    UndoLast,
    Invalid,
]

Model : {
    seed : U64,
    puzzle : U64,
    clues : List(U64),
    shade : List(Bool),
    marks : List(U8),
    undo : List(Undo),
    moves : U64,
    hints : U64,
    won : Bool,
    message : Str,
    history : List(Str),
}

Search : { state : List(U8), found : List(List(Bool)), visits : U64, over : Bool }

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

side : U64
side = 7

cell_count : U64
cell_count = 49

no_cell : U64
no_cell = 49

## The most cells one uniqueness search may visit before it gives up.
budget : U64
budget = 1000

help_line : Str
help_line = "shade B3, keep B3 or clear B3 marks a cell, B3 alone cycles it, hint (-150), undo, new, next after solving, reset"

intro : Str
intro = "Shade cells so each number sees exactly that many white cells along its row and column, itself included, no two shaded cells touch, and the white cells stay connected."

all_cells : List(U64)
all_cells = count_to(cell_count)

lines : List(U64)
lines = count_to(side)

count_to : U64 -> List(U64)
count_to = |n| List.map_with_index(List.repeat(0, n), |_zero, i| i)

# --- the puzzle ------------------------------------------------------------------

init : U64 -> Model
init = |seed| puzzle_model(seed, seed)

puzzle_model : U64, U64 -> Model
puzzle_model = |seed, puzzle| {
    made = generate(puzzle)
    {
        seed: seed,
        puzzle: puzzle,
        clues: made.clues,
        shade: made.shade,
        marks: List.repeat(0, cell_count),
        undo: [],
        moves: 0,
        hints: 0,
        won: Bool.False,
        message: intro,
        history: [],
    }
}

## The orthogonal neighbours of a cell: right, down, left, up.
neighbours : U64 -> List(U64)
neighbours = |c| {
    x = c % side
    y = c / side
    right = if x + 1 < side { [c + 1] } else { [] }
    down = if y + 1 < side { [c + side] } else { [] }
    left = if x > 0 { [c - 1] } else { [] }
    up = if y > 0 { [c - side] } else { [] }
    List.concat(List.concat(right, down), List.concat(left, up))
}

## Which cells are reachable from start through cells that pass ok.
reach : U64, (U64 -> Bool) -> List(Bool)
reach = |start, ok| flood([start], RocList.replace_at(List.repeat(Bool.False, cell_count), start, Bool.True), ok)

flood : List(U64), List(Bool), (U64 -> Bool) -> List(Bool)
flood = |frontier, seen, ok| {
    if list_empty(frontier) {
        seen
    } else {
        out = List.fold(frontier, { seen: seen, next: [] }, |acc, c|
            List.fold(neighbours(c), acc, |a, n| {
                fresh = ok(n) and !(List.get(a.seen, n) ?? Bool.True)
                if fresh { { seen: RocList.replace_at(a.seen, n, Bool.True), next: List.append(a.next, n) } } else { a }
            }))
        flood(out.next, out.seen, ok)
    }
}

## How many separate pieces the cells passing ok form.
parts : (U64 -> Bool) -> U64
parts = |ok| {
    out = List.fold(all_cells, { seen: List.repeat(Bool.False, cell_count), count: 0 }, |acc, c|
        if ok(c) and !(List.get(acc.seen, c) ?? Bool.True) {
            piece = reach(c, ok)
            { seen: List.map_with_index(acc.seen, |s, i| s or (List.get(piece, i) ?? Bool.False)), count: acc.count + 1 }
        } else {
            acc
        })
    out.count
}

## A Fisher-Yates shuffle of 0 to n - 1.
shuffle : U64, U64 -> { items : List(U64), r : U64 }
shuffle = |r, n| shuffle_from(count_to(n), n - 1, r)

shuffle_from : List(U64), U64, U64 -> { items : List(U64), r : U64 }
shuffle_from = |items, i, r| {
    if i == 0 {
        { items: items, r: r }
    } else {
        r1 = Rng.step(r)
        j = r1 % (i + 1)
        a = List.get(items, i) ?? 0
        b = List.get(items, j) ?? 0
        swapped = RocList.replace_at(RocList.replace_at(items, i, b), j, a)
        shuffle_from(swapped, i - 1, r1)
    }
}

at = |items, index| List.get(items, index) ?? 0

## Leading cells of a walk that pass, stopping at the first that does not.
walk : List(U64), (U64 -> Bool) -> U64
walk = |cells, pass| {
    out = List.fold(cells, { n: 0, open: Bool.True }, |acc, k| {
        more = { n: acc.n + 1, open: Bool.True }
        stop = { n: acc.n, open: Bool.False }
        if acc.open and pass(k) { more } else { stop }
    })
    out.n
}

## Cells seen from c along its row and column, c itself included, walking
## outward while pass holds.
sight : U64, (U64 -> Bool) -> U64
sight = |c, pass| {
    x = c % side
    y = c / side
    right = List.map(count_to(side - 1 - x), |i| c + i + 1)
    down = List.map(count_to(side - 1 - y), |i| c + (i + 1) * side)
    left = List.map(count_to(x), |i| c - i - 1)
    up = List.map(count_to(y), |i| c - (i + 1) * side)
    1 + walk(right, pass) + walk(down, pass) + walk(left, pass) + walk(up, pass)
}

## What every white cell of a shading sees, and 0 for shaded cells.
counts : List(Bool) -> List(U64)
counts = |shade| List.map(all_cells, |c|
    if List.get(shade, c) ?? Bool.True { 0 } else { sight(c, |k| !(List.get(shade, k) ?? Bool.True)) })

# --- the solver: 0 undecided, 1 shaded, 2 white ----------------------------------

first_open : List(U8), U64 -> U64
first_open = |state, i| if i >= cell_count or (List.get(state, i) ?? 0) != 1 { i } else { first_open(state, i + 1) }

clue_fits : List(U8), U64, List(U64) -> Bool
clue_fits = |state, k, clues| {
    want = at(clues, k)
    if want == 0 {
        Bool.True
    } else {
        high = sight(k, |j| (List.get(state, j) ?? 0) != 1)
        low = sight(k, |j| (List.get(state, j) ?? 0) == 2)
        low <= want and high >= want
    }
}

## Whether deciding cell c keeps shaded cells apart, the open cells connected
## and every number in c's row and column within reach of its count.
fits : List(U8), U64, List(U64) -> Bool
fits = |state, c, clues| {
    x = c % side
    y = c / side
    spaced = if (List.get(state, c) ?? 0) == 1 {
        left = x > 0 and (List.get(state, c - 1) ?? 0) == 1
        up = c >= side and (List.get(state, c - side) ?? 0) == 1
        if left or up {
            Bool.False
        } else {
            open = |k| (List.get(state, k) ?? 0) != 1
            total = List.count_if(state, |v| v != 1)
            List.count_if(reach(first_open(state, 0), open), |b| b) == total
        }
    } else {
        Bool.True
    }
    spaced and List.all(lines, |i| clue_fits(state, y * side + i, clues) and clue_fits(state, i * side + x, clues))
}

## Up to limit shadings that meet the numbers, searching cells in reading
## order, white before shaded, and giving up past the visit budget.
solve : List(U64), U64 -> { found : List(List(Bool)), over : Bool }
solve = |clues, limit| {
    out = search({ state: List.repeat(0, cell_count), found: [], visits: 0, over: Bool.False }, 0, clues, limit)
    { found: out.found, over: out.over }
}

search : Search, U64, List(U64), U64 -> Search
search = |before, c, clues, limit| {
    s = { ..before, visits: before.visits + 1 }
    if s.visits > budget {
        { ..s, over: Bool.True }
    } else if List.len(s.found) >= limit {
        s
    } else if c == cell_count {
        { ..s, found: List.append(s.found, List.map(s.state, |v| v == 1)) }
    } else {
        options = if at(clues, c) > 0 { [2] } else { [2, 1] }
        done = List.fold(options, s, |acc, v| {
            if List.len(acc.found) >= limit or acc.over {
                acc
            } else {
                trial = RocList.replace_at(acc.state, c, v)
                if fits(trial, c, clues) {
                    search({ ..acc, state: trial }, c + 1, clues, limit)
                } else {
                    acc
                }
            }
        })
        { ..done, state: RocList.replace_at(done.state, c, 0) }
    }
}

## The first cell from i on whose white cell in order holds no number yet.
next_unclued : List(U64), List(U64), List(U64), U64 -> U64
next_unclued = |clues, whites, order, i| {
    c = at(whites, at(order, i))
    if i >= List.len(order) or at(clues, c) == 0 { i } else { next_unclued(clues, whites, order, i + 1) }
}

## The cell whose number rules out the other shading: a cell white in the
## answer but shaded there, or else a white cell that sees a different count.
splitter : List(Bool), List(Bool), List(U64), List(U64) -> U64
splitter = |shade, other, seen, clues| {
    white = |c| !(List.get(shade, c) ?? Bool.True)
    other_shaded = |c| List.get(other, c) ?? Bool.False
    shaded_there = List.keep_if(all_cells, |c| white(c) and other_shaded(c))
    match List.first(shaded_there) {
        Ok(c) => c
        Err(_) => {
            other_seen = counts(other)
            differ = List.keep_if(all_cells, |c| white(c) and !other_shaded(c) and at(clues, c) == 0 and at(other_seen, c) != at(seen, c))
            List.first(differ) ?? no_cell
        }
    }
}

generate : U64 -> { clues : List(U64), shade : List(Bool) }
generate = |puzzle| {
    r1 = Rng.step(U64.bitwise_xor(puzzle, 11400714819323198485))
    target = 9 + r1 % 5
    start = { shade: List.repeat(Bool.False, cell_count), count: 0, r: r1 }
    shaded = List.fold(List.repeat(0, 80), start, |acc, _k| {
        r2 = Rng.step(acc.r)
        c = r2 % cell_count
        taken = List.get(acc.shade, c) ?? Bool.True
        crowded = List.any(neighbours(c), |n| List.get(acc.shade, n) ?? Bool.False)
        if acc.count >= target or taken or crowded {
            { ..acc, r: r2 }
        } else {
            trial = RocList.replace_at(acc.shade, c, Bool.True)
            if parts(|k| !(List.get(trial, k) ?? Bool.True)) == 1 {
                { shade: trial, count: acc.count + 1, r: r2 }
            } else {
                { ..acc, r: r2 }
            }
        }
    })
    shade = shaded.shade
    seen = counts(shade)
    whites = List.keep_if(all_cells, |c| !(List.get(shade, c) ?? Bool.True))
    order = shuffle(shaded.r, List.len(whites)).items
    first_clues = List.fold(List.take_first(order, 6), List.repeat(0, cell_count), |clues, i| {
        c = at(whites, i)
        RocList.replace_at(clues, c, at(seen, c))
    })
    settled = List.fold(all_cells, { clues: first_clues, next: 6, done: Bool.False }, |acc, _round| {
        if acc.done {
            acc
        } else {
            result = solve(acc.clues, 2)
            if result.over {
                i = next_unclued(acc.clues, whites, order, acc.next)
                c = at(whites, at(order, i))
                { ..acc, clues: RocList.replace_at(acc.clues, c, at(seen, c)), next: i }
            } else {
                match List.first(List.keep_if(result.found, |s| s != shade)) {
                    Ok(other) => {
                        pick = splitter(shade, other, seen, acc.clues)
                        { ..acc, clues: RocList.replace_at(acc.clues, pick, at(seen, pick)) }
                    }
                    Err(_) => { ..acc, done: Bool.True }
                }
            }
        }
    })
    { clues: settled.clues, shade: shade }
}

# --- the player's grid -------------------------------------------------------------

mark_at : Model, U64 -> U8
mark_at = |model, c| List.get(model.marks, c) ?? 0

clue_at : Model, U64 -> U64
clue_at = |model, c| at(model.clues, c)

is_white : Model, U64 -> Bool
is_white = |model, c| mark_at(model, c) != 1

shaded_count : Model -> U64
shaded_count = |model| List.count_if(model.marks, |m| m == 1)

seen_from : Model, U64 -> U64
seen_from = |model, c| sight(c, |k| is_white(model, k))

## Numbers that do not yet see exactly their count.
clues_off : Model -> U64
clues_off = |model| List.count_if(all_cells, |c| clue_at(model, c) > 0 and seen_from(model, c) != clue_at(model, c))

## A number that already sees fewer cells than its count, which shading more
## can never fix.
short : Model, U64 -> Bool
short = |model, c| clue_at(model, c) > 0 and seen_from(model, c) < clue_at(model, c)

## A shaded cell beside another shaded cell.
touches : Model, U64 -> Bool
touches = |model, c| mark_at(model, c) == 1 and List.any(neighbours(c), |n| mark_at(model, n) == 1)

touching : Model -> U64
touching = |model| List.fold(all_cells, 0, |count, c| {
    here = mark_at(model, c) == 1
    across = if here and c % side + 1 < side and mark_at(model, c + 1) == 1 { 1 } else { 0 }
    below = if here and c + side < cell_count and mark_at(model, c + side) == 1 { 1 } else { 0 }
    count + across + below
})

white_parts : Model -> U64
white_parts = |model| parts(|k| is_white(model, k))

solved : Model -> Bool
solved = |model| clues_off(model) == 0 and touching(model) == 0 and white_parts(model) == 1

## Arcade score from the public grid only, never the hidden shading: 50 per
## shaded cell, -50 per touching pair, -25 per number off its count, -150
## per hint spent and +500 for solving. Signed, since an untouched puzzle
## with numbers already off their count starts below zero.
score : Model -> I64
score = |model| {
    win_bonus = if model.won { 500 } else { 0 }
    shaded_count(model).to_i64_wrap() * 50 - touching(model).to_i64_wrap() * 50 - clues_off(model).to_i64_wrap() * 25 - model.hints.to_i64_wrap() * 150 + win_bonus
}

## Solve grade by hints spent: S clean, A for 1-2, B for 3-5, C beyond.
grade_of_hints : U64 -> Str
grade_of_hints = |hints| if hints == 0 { "S" } else if hints <= 2 { "A" } else if hints <= 5 { "B" } else { "C" }

grade : Model -> Str
grade = |model| grade_of_hints(model.hints)

# --- commands --------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    command = parse_command(raw)
    next = apply(model, command)
    if next == model {
        model
    } else {
        match command {
            Reset => next
            _ => { ..next, history: List.append(model.history, canonical(next, command)) }
        }
    }
}

apply : Model, Command -> Model
apply = |model, command| match command {
    Reset => init(model.seed)
    NewPuzzle => {
        fresh = puzzle_model(model.seed, Rng.step(model.puzzle))
        { ..fresh, message: "New puzzle." }
    }
    NextPuzzle =>
        if model.won {
            fresh = puzzle_model(model.seed, Rng.step(model.puzzle))
            { ..fresh, message: "Next puzzle." }
        } else {
            model
        }
    Hint => apply_hint(model)
    Mark(cell, mark) => set_mark(model, cell, mark)
    Cycle(cell) => set_mark(model, cell, (mark_at(model, cell) + 1) % 3)
    UndoLast =>
        if model.won {
            model
        } else {
            match List.last(model.undo) {
                Ok(entry) => {
                    marks = RocList.replace_at(model.marks, entry.cell, entry.mark)
                    { ..model, marks: marks, undo: List.drop_last(model.undo, 1), message: "Undid the change to ${cell_name(entry.cell)}." }
                }
                Err(_) => model
            }
        }
    Invalid => model
}

## Marks a cell as unknown (0), shaded (1) or kept white (2), unless the puzzle
## is solved, the cell holds a number or it already holds that mark.
set_mark : Model, U64, U8 -> Model
set_mark = |model, cell, mark| {
    old = mark_at(model, cell)
    if model.won or clue_at(model, cell) > 0 or old == mark {
        model
    } else {
        marked = { ..model, marks: RocList.replace_at(model.marks, cell, mark), undo: List.append(model.undo, { cell: cell, mark: old }), moves: model.moves + 1 }
        if solved(marked) {
            won_model = { ..marked, won: Bool.True }
            { ..won_model, message: "Solved in ${won_model.moves.to_str()} moves. Grade ${grade(won_model)}. Score ${score(won_model).to_str()}." }
        } else if mark == 1 {
            { ..marked, message: "${cell_name(cell)} is shaded." }
        } else if mark == 2 {
            { ..marked, message: "${cell_name(cell)} is kept white." }
        } else {
            { ..marked, message: "Cleared ${cell_name(cell)}." }
        }
    }
}

## A hint shades the first cell, in reading order, that should be shaded but
## is not; failing that it clears the first wrongly shaded cell. Only that
## one cell of the hidden shading is revealed. The change goes through
## set_mark, so it counts as a move and undo takes the mark back, but the
## hint itself is charged first and never refunded. Refused once solved, and
## a no-op when the shading already matches the answer.
apply_hint : Model -> Model
apply_hint = |model| {
    if model.won {
        model
    } else {
        missing = List.keep_if(all_cells, |c| (List.get(model.shade, c) ?? Bool.False) and mark_at(model, c) != 1)
        wrong = List.keep_if(all_cells, |c| mark_at(model, c) == 1 and !(List.get(model.shade, c) ?? Bool.True))
        match List.first(missing) {
            Ok(cell) => hinted(model, cell, 1, "shade")
            Err(_) =>
                match List.first(wrong) {
                    Ok(cell) => hinted(model, cell, 0, "clear")
                    Err(_) => model
                }
        }
    }
}

hinted : Model, U64, U8, Str -> Model
hinted = |model, cell, mark, action| {
    charged = { ..model, hints: model.hints + 1 }
    result = set_mark(charged, cell, mark)
    if result == charged {
        model
    } else if result.won {
        { ..result, message: "Hint: ${action} ${cell_name(cell)}. ${result.message}" }
    } else {
        { ..result, message: "Hint: ${action} ${cell_name(cell)}." }
    }
}

mark_word : U8 -> Str
mark_word = |mark| if mark == 1 { "shade" } else if mark == 2 { "keep" } else { "clear" }

canonical : Model, Command -> Str
canonical = |next, command| match command {
    Reset => "reset"
    NewPuzzle => "new"
    NextPuzzle => "next"
    Hint => "hint"
    Mark(cell, _mark) => "${mark_word(mark_at(next, cell))} ${cell_name(cell)}"
    Cycle(cell) => "${mark_word(mark_at(next, cell))} ${cell_name(cell)}"
    UndoLast => "undo"
    Invalid => ""
}

cell_name : U64 -> Str
cell_name = |cell| {
    letter = bytes_to_str([(cell / side + 65).to_u8_wrap()], "?")
    "${letter}${(cell % side + 1).to_str()}"
}

## A cell name such as b3: row letter a-g, then column 1-7.
parse_cell : Str -> U64
parse_cell = |word| {
    bytes = Str.to_utf8(word)
    letter = List.get(bytes, 0) ?? 0
    digit = List.get(bytes, 1) ?? 0
    if List.len(bytes) == 2 and letter >= 97 and letter <= 103 and digit >= 49 and digit <= 55 {
        (letter - 97).to_u64() * side + (digit - 49).to_u64()
    } else {
        no_cell
    }
}

## clear, shade or keep as 0, 1 or 2, and 3 for any other word.
mark_code : Str -> U8
mark_code = |word| if word == "clear" { 0 } else if word == "shade" { 1 } else if word == "keep" { 2 } else { 3 }

parse_command : Str -> Command
parse_command = |raw| {
    if Str.count_utf8_bytes(raw) > 200 {
        Invalid
    } else {
        text = lower_ascii(Str.trim(raw))
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        count = List.len(args)
        first = List.get(args, 0) ?? ""
        second = List.get(args, 1) ?? ""
        if Str.starts_with(text, "{") {
            event(raw)
        } else if text == "reset" {
            Reset
        } else if text == "new" {
            NewPuzzle
        } else if text == "next" {
            NextPuzzle
        } else if text == "hint" {
            Hint
        } else if text == "undo" {
            UndoLast
        } else if count == 1 and parse_cell(first) != no_cell {
            Cycle(parse_cell(first))
        } else if count == 2 and mark_code(first) <= 2 and parse_cell(second) != no_cell {
            Mark(parse_cell(second), mark_code(first))
        } else {
            Invalid
        }
    }
}

## A primary click on a cell of the text view cycles its mark.
event : Str -> Command
event = |raw| match RocJson.decode(raw) {
    Ok(doc) => {
        tap = Pointer.read(doc)
        valid = tap.release and tap.button == "primary" and tap.is_click
        x = tap.x
        y = tap.y
        if valid and x >= 3 and y >= 1 and (x - 3) / 3 < side and y - 1 < side {
            Cycle((y - 1) * side + (x - 3) / 3)
        } else {
            Invalid
        }
    }
    Err(_) => Invalid
}

# --- views and records ---------------------------------------------------------------

pad2 : U64 -> Str
pad2 = |n| if n < 10 { " ${n.to_str()}" } else { n.to_str() }

## Three characters per cell: a number with ! when it sees too few, ## for a
## shaded cell with ! when it touches another, o kept white, or a dot.
cell_text : Model, U64 -> Str
cell_text = |model, c| {
    clue = clue_at(model, c)
    mark = mark_at(model, c)
    if clue > 0 {
        flag = if short(model, c) { "!" } else { " " }
        "${flag}${pad2(clue)}"
    } else if mark == 1 {
        if touches(model, c) { "!##" } else { " ##" }
    } else if mark == 2 {
        "  o"
    } else {
        "  ."
    }
}

grid_lines : Model -> List(Str)
grid_lines = |model| {
    header = "   ${Str.join_with(List.map(lines, |col| "  ${(col + 1).to_str()}"), "")}"
    rows = List.map(lines, |row| {
        letter = bytes_to_str([(row + 65).to_u8_wrap()], "?")
        "${letter}  ${Str.join_with(List.map(lines, |col| cell_text(model, row * side + col)), "")}"
    })
    List.concat([header], rows)
}

status_line : Model -> Str
status_line = |model| {
    grade_part = if model.won { " · Grade ${grade(model)}" } else { "" }
    "Shaded ${shaded_count(model).to_str()} · Clues off ${clues_off(model).to_str()} · Touching ${touching(model).to_str()} · White parts ${white_parts(model).to_str()} · Moves ${model.moves.to_str()} · Score ${score(model).to_str()} · Hints ${model.hints.to_str()}${grade_part}"
}

view : Model -> Str
view = |model| {
    state = if model.won { "solved" } else { "solving" }
    title = "KUROMASU 7x7  seed=${model.seed.to_str()}  puzzle ${model.puzzle.to_str()}  ${state}"
    "${title}\n${Str.join_with(grid_lines(model), "\n")}\n${status_line(model)}\n${model.message}\n[Hint] [Undo] [Next] [Reset]\n${help_line}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

## A deterministic digest of the puzzle and the player's marks.
hash : Model -> U64
hash = |model| {
    won_flag = if model.won { 1 } else { 0 }
    words = List.append(model.marks, won_flag)
    List.fold(words, Rng.step(U64.bitwise_xor(model.puzzle, 1442695040888963407)), |h, w| Rng.step(U64.bitwise_xor(h, w.to_u64())))
}

clue_text : Model -> Str
clue_text = |model| Str.join_with(List.map(model.clues, |n| n.to_str()), ",")

## Public records hold the numbers and the player's marks, never the hidden shading.
records : Model -> Str
records = |model| {
    outcome = if model.won { "won" } else { "in_progress" }
    grade_text = if model.won { grade(model) } else { "-" }
    cells = Str.join_with(List.map(model.marks, |m| if m == 1 { "#" } else if m == 2 { "o" } else { "." }), "")
    RocJson.encode_or(RocJson.Object([
        { key: "app_id", value: RocJson.String("kuromasu") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "puzzle", value: RocJson.String(model.puzzle.to_str()) },
        { key: "clues", value: RocJson.String(clue_text(model)) },
        { key: "cells", value: RocJson.String(cells) },
        { key: "shaded", value: RocJson.Number(shaded_count(model).to_str()) },
        { key: "clues_off", value: RocJson.Number(clues_off(model).to_str()) },
        { key: "touching", value: RocJson.Number(touching(model).to_str()) },
        { key: "white_parts", value: RocJson.Number(white_parts(model).to_str()) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "grade", value: RocJson.String(grade_text) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "board", value: RocJson.String(Str.join_with(grid_lines(model), "\n")) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "history_length", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("kuromasu") },
            { key: "result_kind", value: RocJson.String("puzzle") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome) },
            { key: "summary", value: RocJson.String("${shaded_count(model).to_str()} shaded cells, ${model.moves.to_str()} moves, score ${score(model).to_str()}") },
        ]) },
    ]), "{}")
}

## Canonical complete state: the seed and every accepted command, plus the
## hash, which must agree with a replay of the commands.
snapshot : Model -> Str
snapshot = |model| HistorySave.write(model.seed, model.history, hash(model))

restore : Str -> Model
restore = |text| HistorySave.restore(text, init, |m, line| update(m, 0, line), |m| m.history, hash)

# --- small helpers -------------------------------------------------------------------

list_empty = |items| List.len(items) == 0

bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
lower_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }), "")


# --- tests -------------------------------------------------------------------------

play : U64, List(Str) -> Model
play = |seed, commands| List.fold(commands, init(seed), |m, command| update(m, 0, command))

## Every cell of the hidden shading, shaded in reading order.
solve_commands : Model -> List(Str)
solve_commands = |model| List.map(List.keep_if(all_cells, |c| List.get(model.shade, c) ?? Bool.False), |c| "shade ${cell_name(c)}")

shade_text : Model -> Str
shade_text = |model| Str.join_with(List.map(model.shade, |s| if s { "#" } else { "." }), "")

## List.set reports an index out of range; every index here is in range.

expect clue_text(init(0)) == "0,0,0,4,0,0,0,0,0,0,0,0,0,0,2,0,0,0,5,0,6,0,7,0,5,0,0,4,0,0,0,4,0,0,0,0,0,0,0,0,0,0,0,0,5,0,0,0,0"
expect shade_text(init(0)) == "....#..#..#..#..#....#...#....#..#..#.#..#....#.."
expect clue_text(init(7)) == "0,0,0,0,0,0,0,3,5,0,0,0,0,0,0,0,9,0,12,0,7,0,0,4,0,0,4,0,8,0,0,0,0,0,9,0,3,0,0,0,0,0,3,5,3,0,9,0,0"
expect shade_text(init(7)) == "#.#...#...#.#.#.......#.#..#.......#.#..#....#..."

# Every seeded deal has exactly one answer, the hidden shading, found within budget.
expect List.all([0, 7, 42], |seed| {
    m = init(seed)
    result = solve(m.clues, 2)
    !result.over and result.found == [m.shade]
})

# Shading the hidden cells wins.
expect List.all([0, 7, 42], |seed| play(seed, solve_commands(init(seed))).won)

expect sight(24, |_k| Bool.True) == 13 and sight(0, |k| k != 2 and k != 14) == 3

expect hash(init(0)) == 7977259229271556101 and score(init(0)) == -225 and status_line(init(0)) == "Shaded 0 · Clues off 9 · Touching 0 · White parts 1 · Moves 0 · Score -225 · Hints 0"

expect {
    m = play(0, solve_commands(init(0)))
    m.won and m.moves == 13 and m.hints == 0 and score(m) == 1150 and grade(m) == "S" and m.message == "Solved in 13 moves. Grade S. Score 1150." and Str.contains(status_line(m), "Score 1150 · Hints 0 · Grade S") and hash(m) == 12611323117471757329 and List.len(m.history) == 13 and update(m, 0, "keep a1") == m and update(m, 0, "undo") == m and update(m, 0, "hint") == m
}

expect {
    click = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":7,\"y\":3}"
    m = play(0, ["b3", "b3", "shade a1", "keep a2", "undo", "clear a1", click])
    m.history == ["shade B3", "keep B3", "shade A1", "keep A2", "undo", "clear A1", "shade C2"] and m.message == "C2 is shaded." and hash(m) == 17007642373737287522
}

expect {
    m = play(0, ["shade a2", "shade b1", "shade f6", "shade f7"])
    touching(m) == 1 and white_parts(m) == 2 and shaded_count(m) == 4 and clues_off(m) == 9 and hash(m) == 10277766061864954244 and !m.won
}

expect {
    m = play(0, ["new"])
    m.puzzle == 8748534153485358512 and clue_text(m) == "0,0,0,0,0,5,0,0,0,0,0,12,0,0,3,0,8,0,0,9,9,0,0,0,0,0,7,0,0,9,0,7,0,0,10,0,0,0,3,0,0,0,0,6,0,0,0,0,0" and shade_text(m) == "#.#.#.#........#........#...#........#..#....#..#" and hash(m) == 12767368255588485592 and m.history == ["new"] and update(m, 0, "reset") == init(0)
}

expect {
    rows = grid_lines(play(0, ["shade b3", "keep a2", "shade d6", "shade a3", "shade a5", "shade b4"]))
    rows == ["     1  2  3  4  5  6  7", "A    .  o!##! 4 ##  .  .", "B    .  .!##!##  .  .  .", "C    2  .  .  .  5  .  6", "D    .  7  .  5  . ##  4", "E    .  .  .  4  .  .  .", "F    .  .  .  .  .  .  .", "G    .  .  5  .  .  .  ."]
}

# The public records never carry the hidden shading.
expect {
    text = records(init(0))
    !Str.contains(text, shade_text(init(0))) and Str.contains(text, "\"cells\":\".................................................\"") and Str.contains(text, "\"clues_off\":9") and Str.contains(text, "\"score\":-225") and Str.contains(text, "\"hints\":0") and Str.contains(text, "\"grade\":\"-\"")
}

# Snapshots replay to the same grid and refuse tampering.
expect {
    m = play(3, ["shade a1", "b2", "b2", "undo", "new", "a2", "keep g7", "keep g6"])
    text = snapshot(m)
    forged = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("3") },
        { key: "history", value: RocJson.from_strings(m.history) },
        { key: "hash", value: RocJson.String("1") },
    ]), "{}")
    m.history == ["shade A1", "shade B2", "keep B2", "undo", "new", "shade A2", "keep G7"] and hash(m) == 18301105213669492941 and restore(text) == m and restore(forged) == init(0) and restore("{}") == init(0)
}

# Rejected commands, numbered cells included, leave the model exactly as it was.
expect {
    m = init(0)
    List.all(["", "h1", "a8", "shade", "paint a1", "shade a1 b1", "undo", "reset", "next", "fly", "clear a1", "shade a4", "a4", "keep c1", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":2,\"y\":1}"], |bad| update(m, 0, bad) == m)
}

# A hint shades the first missing cell of the answer, names it, and costs
# score; undo takes the mark back but never refunds the hint.
expect {
    m = play(0, ["hint"])
    undone = update(m, 0, "undo")
    mark_at(m, 4) == 1 and m.hints == 1 and m.moves == 1 and m.message == "Hint: shade A5." and m.history == ["hint"] and score(m) == -325 and Str.contains(view(m), "[Hint] [Undo] [Next] [Reset]") and mark_at(undone, 4) == 0 and undone.hints == 1 and score(undone) == -375 and undone.history == ["hint", "undo"]
}

# Hinting repeatedly shades the whole answer and solves, at grade C.
expect {
    m = play(0, List.repeat("hint", 13))
    m.won and m.hints == 13 and m.moves == 13 and grade(m) == "C" and score(m) == -800 and m.message == "Hint: shade G5. Solved in 13 moves. Grade C. Score -800." and List.all(m.history, |line| line == "hint")
}

# With every answer cell shaded, a hint clears the wrongly shaded cell
# instead, and that clear can be the solving move.
expect {
    m = play(0, List.concat(["shade a1"], solve_commands(init(0))))
    hinted_model = update(m, 0, "hint")
    !m.won and hinted_model.won and mark_at(hinted_model, 0) == 0 and hinted_model.hints == 1 and grade(hinted_model) == "A" and score(hinted_model) == 1000 and hinted_model.message == "Hint: clear A1. Solved in 15 moves. Grade A. Score 1000."
}

# Next is refused before solving and deals the following puzzle after it,
# resetting moves and hints while keeping the canonical history.
expect {
    solved_model = play(0, solve_commands(init(0)))
    m = update(solved_model, 0, "next")
    update(init(0), 0, "next") == init(0) and !m.won and m.puzzle == 8748534153485358512 and m.moves == 0 and m.hints == 0 and m.message == "Next puzzle." and List.len(m.history) == 14 and List.last(m.history) == Ok("next") and restore(snapshot(m)) == m
}

# Snapshots replay hints, undos of hints and re-hints to the same model.
expect {
    m = play(0, ["hint", "hint", "undo", "hint"])
    m.hints == 3 and m.history == ["hint", "hint", "undo", "hint"] and restore(snapshot(m)) == m
}

# Grade bands by hints spent.
expect grade_of_hints(0) == "S" and grade_of_hints(1) == "A" and grade_of_hints(2) == "A" and grade_of_hints(3) == "B" and grade_of_hints(5) == "B" and grade_of_hints(6) == "C"
