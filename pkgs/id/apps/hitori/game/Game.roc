import lib.RocJson

# Hitori: a seeded 7x7 grid of digits 1 to 7. The seed builds a shuffled Latin
# square, shades a scattered set of cells that never touch and keep the white
# cells connected, then rewrites each shaded cell to repeat a white digit in its
# row or column. The player shades cells and wins when no digit repeats among
# the white cells of any row or column, no two shaded cells touch and the white
# cells are one piece, whatever the hidden shading says.

Undo : { cell : U64, mark : U8 }

Command : [
    Reset,
    NewPuzzle,
    Mark(U64, U8),
    Cycle(U64),
    UndoLast,
    Invalid,
]

Model : {
    seed : U64,
    puzzle : U64,
    digits : List(U8),
    shade : List(Bool),
    marks : List(U8),
    undo : List(Undo),
    moves : U64,
    won : Bool,
    message : Str,
    history : List(Str),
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

side : U64
side = 7

cell_count : U64
cell_count = 49

no_cell : U64
no_cell = 49

help_line : Str
help_line = "shade B3, keep B3 or clear B3 marks a cell, B3 alone cycles it, undo, new, reset"

intro : Str
intro = "Shade cells so no number repeats among the white cells of a row or column, no two shaded cells touch, and the white cells stay connected."

all_cells : List(U64)
all_cells = List.map_with_index(List.repeat(0, cell_count), |_zero, i| i)

# --- the puzzle ------------------------------------------------------------------

init : U64 -> Model
init = |seed| puzzle_model(seed, seed)

puzzle_model : U64, U64 -> Model
puzzle_model = |seed, puzzle| {
    made = generate(puzzle)
    {
        seed: seed,
        puzzle: puzzle,
        digits: made.digits,
        shade: made.shade,
        marks: List.repeat(0, cell_count),
        undo: [],
        moves: 0,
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

## Every cell reachable from start through cells that pass ok, in index order.
component : U64, (U64 -> Bool) -> List(U64)
component = |start, ok| {
    seen = flood([start], set_at(List.repeat(Bool.False, cell_count), start, Bool.True), ok)
    List.keep_if(all_cells, |c| List.get(seen, c) ?? Bool.False)
}

flood : List(U64), List(Bool), (U64 -> Bool) -> List(Bool)
flood = |frontier, seen, ok| {
    if list_empty(frontier) {
        seen
    } else {
        out = List.fold(frontier, { seen: seen, next: [] }, |acc, c|
            List.fold(neighbours(c), acc, |a, n| {
                fresh = ok(n) and !(List.get(a.seen, n) ?? Bool.True)
                if fresh { { seen: set_at(a.seen, n, Bool.True), next: List.append(a.next, n) } } else { a }
            }))
        flood(out.next, out.seen, ok)
    }
}

## How many separate pieces the cells passing ok form.
parts : (U64 -> Bool) -> U64
parts = |ok| {
    out = List.fold(all_cells, { seen: [], count: 0 }, |acc, c|
        if ok(c) and !List.contains(acc.seen, c) {
            { seen: List.concat(acc.seen, component(c, ok)), count: acc.count + 1 }
        } else {
            acc
        })
    out.count
}

## A Fisher-Yates shuffle of 0 to n - 1.
shuffle : U64, U64 -> { items : List(U64), r : U64 }
shuffle = |r, n| shuffle_from(List.map_with_index(List.repeat(0, n), |_zero, i| i), n - 1, r)

shuffle_from : List(U64), U64, U64 -> { items : List(U64), r : U64 }
shuffle_from = |items, i, r| {
    if i == 0 {
        { items: items, r: r }
    } else {
        r1 = xorshift(r)
        j = r1 % (i + 1)
        a = List.get(items, i) ?? 0
        b = List.get(items, j) ?? 0
        swapped = set_at(set_at(items, i, b), j, a)
        shuffle_from(swapped, i - 1, r1)
    }
}

at = |items, index| List.get(items, index) ?? 0

generate : U64 -> { digits : List(U8), shade : List(Bool) }
generate = |puzzle| {
    r0 = U64.bitwise_xor(puzzle, 11400714819323198485)
    rows = shuffle(r0, side)
    cols = shuffle(rows.r, side)
    syms = shuffle(cols.r, side)
    latin = List.map(all_cells, |c| (at(syms.items, (at(rows.items, c / side) + at(cols.items, c % side)) % side) + 1).to_u8_wrap())
    r1 = xorshift(syms.r)
    target = 11 + r1 % 5
    start = { shade: List.repeat(Bool.False, cell_count), count: 0, r: r1 }
    shaded = List.fold(List.repeat(0, 80), start, |acc, _k| {
        r2 = xorshift(acc.r)
        c = r2 % cell_count
        taken = List.get(acc.shade, c) ?? Bool.True
        crowded = List.any(neighbours(c), |n| List.get(acc.shade, n) ?? Bool.False)
        if acc.count >= target or taken or crowded {
            { ..acc, r: r2 }
        } else {
            trial = set_at(acc.shade, c, Bool.True)
            if parts(|k| !(List.get(trial, k) ?? Bool.True)) == 1 {
                { shade: trial, count: acc.count + 1, r: r2 }
            } else {
                { ..acc, r: r2 }
            }
        }
    })
    shade = shaded.shade
    white_cell = |k| !(List.get(shade, k) ?? Bool.True)
    lines = List.map_with_index(List.repeat(0, side), |_zero, i| i)
    filled = List.fold(all_cells, { digits: latin, r: shaded.r }, |acc, c| {
        if white_cell(c) {
            acc
        } else {
            x = c % side
            y = c / side
            row_cells = List.map(lines, |i| y * side + i)
            col_cells = List.map(lines, |i| i * side + x)
            cands = List.fold(List.concat(row_cells, col_cells), [], |found, k| {
                d = List.get(latin, k) ?? 0
                if white_cell(k) and !List.contains(found, d) { List.append(found, d) } else { found }
            })
            r3 = xorshift(acc.r)
            pick = List.get(cands, r3 % List.len(cands)) ?? 0
            { digits: set_at(acc.digits, c, pick), r: r3 }
        }
    })
    { digits: filled.digits, shade: shade }
}

# --- the player's grid -------------------------------------------------------------

mark_at : Model, U64 -> U8
mark_at = |model, c| List.get(model.marks, c) ?? 0

digit_at : Model, U64 -> U8
digit_at = |model, c| List.get(model.digits, c) ?? 0

is_white : Model, U64 -> Bool
is_white = |model, c| mark_at(model, c) != 1

shaded_count : Model -> U64
shaded_count = |model| List.count_if(model.marks, |m| m == 1)

## A white cell whose digit another white cell in its row or column repeats.
repeated : Model, U64 -> Bool
repeated = |model, c| {
    if !is_white(model, c) {
        Bool.False
    } else {
        x = c % side
        y = c / side
        d = digit_at(model, c)
        clash = |k| k != c and is_white(model, k) and digit_at(model, k) == d
        List.any(List.map_with_index(List.repeat(0, side), |_zero, i| i), |i| clash(y * side + i) or clash(i * side + x))
    }
}

repeats : Model -> U64
repeats = |model| List.count_if(all_cells, |c| repeated(model, c))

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
solved = |model| repeats(model) == 0 and touching(model) == 0 and white_parts(model) == 1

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
        fresh = puzzle_model(model.seed, xorshift(model.puzzle))
        { ..fresh, message: "New puzzle." }
    }
    Mark(cell, mark) => set_mark(model, cell, mark)
    Cycle(cell) => set_mark(model, cell, (mark_at(model, cell) + 1) % 3)
    UndoLast =>
        if model.won {
            model
        } else {
            match List.last(model.undo) {
                Ok(entry) => {
                    marks = set_at(model.marks, entry.cell, entry.mark)
                    { ..model, marks: marks, undo: List.drop_last(model.undo, 1), message: "Undid the change to ${cell_name(entry.cell)}." }
                }
                Err(_) => model
            }
        }
    Invalid => model
}

## Marks a cell as unknown (0), shaded (1) or kept white (2), unless the puzzle
## is solved or the cell already holds that mark.
set_mark : Model, U64, U8 -> Model
set_mark = |model, cell, mark| {
    old = mark_at(model, cell)
    if model.won or old == mark {
        model
    } else {
        marked = { ..model, marks: set_at(model.marks, cell, mark), undo: List.append(model.undo, { cell: cell, mark: old }), moves: model.moves + 1 }
        if solved(marked) {
            { ..marked, won: Bool.True, message: "Solved in ${marked.moves.to_str()} moves." }
        } else if mark == 1 {
            { ..marked, message: "${cell_name(cell)} is shaded." }
        } else if mark == 2 {
            { ..marked, message: "${cell_name(cell)} is kept white." }
        } else {
            { ..marked, message: "Cleared ${cell_name(cell)}." }
        }
    }
}

mark_word : U8 -> Str
mark_word = |mark| if mark == 1 { "shade" } else if mark == 2 { "keep" } else { "clear" }

canonical : Model, Command -> Str
canonical = |next, command| match command {
    Reset => "reset"
    NewPuzzle => "new"
    Mark(cell, _mark) => "${mark_word(mark_at(next, cell))} ${cell_name(cell)}"
    Cycle(cell) => "${mark_word(mark_at(next, cell))} ${cell_name(cell)}"
    UndoLast => "undo"
    Invalid => ""
}

cell_name : U64 -> Str
cell_name = |cell| {
    letter = bytes_to_str([(65 + cell / side).to_u8_wrap()], "?")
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
        valid = string_field(doc, "type") == "pointer" and string_field(doc, "event") == "release" and string_field(doc, "button") == "primary" and bool_field(doc, "is_click") and has_numeric_field(doc, "x") and has_numeric_field(doc, "y")
        x = number_field(doc, "x")
        y = number_field(doc, "y")
        if valid and x >= 3 and y >= 1 and (x - 3) / 2 < side and y - 1 < side {
            Cycle((y - 1) * side + (x - 3) / 2)
        } else {
            Invalid
        }
    }
    Err(_) => Invalid
}

# --- views and records ---------------------------------------------------------------

## Before each digit: # shaded, ! a white repeat, o kept white, or a space.
marker : Model, U64 -> Str
marker = |model, c| {
    mark = mark_at(model, c)
    if mark == 1 { "#" } else if repeated(model, c) { "!" } else if mark == 2 { "o" } else { " " }
}

grid_lines : Model -> List(Str)
grid_lines = |model| {
    columns = List.map_with_index(List.repeat(0, side), |_zero, i| i)
    header = "   ${Str.join_with(List.map(columns, |col| " ${(col + 1).to_str()}"), "")}"
    rows = List.map(columns, |row| {
        letter = bytes_to_str([(65 + row).to_u8_wrap()], "?")
        "${letter}  ${Str.join_with(List.map(columns, |col| "${marker(model, row * side + col)}${digit_at(model, row * side + col).to_str()}"), "")}"
    })
    List.concat([header], rows)
}

status_line : Model -> Str
status_line = |model| "Shaded ${shaded_count(model).to_str()} · Repeats ${repeats(model).to_str()} · Touching ${touching(model).to_str()} · White parts ${white_parts(model).to_str()} · Moves ${model.moves.to_str()}"

view : Model -> Str
view = |model| {
    state = if model.won { "solved" } else { "solving" }
    title = "HITORI 7x7  seed=${model.seed.to_str()}  puzzle ${model.puzzle.to_str()}  ${state}"
    "${title}\n${Str.join_with(grid_lines(model), "\n")}\n${status_line(model)}\n${model.message}\n${help_line}"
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
    List.fold(words, xorshift(U64.bitwise_xor(model.puzzle, 6364136223846793005)), |h, w| xorshift(U64.bitwise_xor(h, w.to_u64())))
}

## Public records hold the digits and the player's marks, never the hidden shading.
records : Model -> Str
records = |model| {
    outcome = if model.won { "won" } else { "in_progress" }
    digits = Str.join_with(List.map(model.digits, |d| d.to_str()), "")
    cells = Str.join_with(List.map(model.marks, |m| if m == 1 { "#" } else if m == 2 { "o" } else { "." }), "")
    encode(RocJson.Object([
        { key: "app_id", value: RocJson.String("hitori") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "puzzle", value: RocJson.String(model.puzzle.to_str()) },
        { key: "digits", value: RocJson.String(digits) },
        { key: "cells", value: RocJson.String(cells) },
        { key: "shaded", value: RocJson.Number(shaded_count(model).to_str()) },
        { key: "repeats", value: RocJson.Number(repeats(model).to_str()) },
        { key: "touching", value: RocJson.Number(touching(model).to_str()) },
        { key: "white_parts", value: RocJson.Number(white_parts(model).to_str()) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "board", value: RocJson.String(Str.join_with(grid_lines(model), "\n")) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "history_length", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("hitori") },
            { key: "result_kind", value: RocJson.String("puzzle") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome) },
            { key: "summary", value: RocJson.String("${shaded_count(model).to_str()} shaded cells, ${model.moves.to_str()} moves") },
        ]) },
    ]))
}

## Canonical complete state: the seed and every accepted command, plus the
## hash, which must agree with a replay of the commands.
snapshot : Model -> Str
snapshot = |model| encode(RocJson.Object([
    { key: "version", value: RocJson.Number("1") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "history", value: RocJson.Array(List.map(model.history, |step| RocJson.String(step))) },
    { key: "hash", value: RocJson.String(hash(model).to_str()) },
]))

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        fields_valid = List.all(["version", "seed", "history", "hash"], |key| has_field(doc, key))
        numbers_valid = has_numeric_field(doc, "version") and has_numeric_field(doc, "seed")
        history = strings_field(doc, "history")
        replay = List.fold(history, { model: init(number_field(doc, "seed")), ok: Bool.True }, |acc, step| {
            next = update(acc.model, 0, step)
            { model: next, ok: acc.ok and next != acc.model }
        })
        rebuilt = replay.model
        valid = fields_valid and numbers_valid and has_array_field(doc, "history") and number_field(doc, "version") == 1 and replay.ok and rebuilt.history == history and hash(rebuilt).to_str() == string_field(doc, "hash")
        if valid { rebuilt } else { init(0) }
    }
    Err(_) => init(0)
}

# --- small helpers -------------------------------------------------------------------

list_empty = |items| List.len(items) == 0

xorshift : U64 -> U64
xorshift = |state| {
    s = if state == 0 { 88172645463325252 } else { state }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
lower_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }), "")

encode = |json| match RocJson.encode(json) { Ok(text) => text Err(_) => "{}" }
field = |json, key| match RocJson.get(json, key) { Ok(value) => value Err(_) => RocJson.Null }
has_field = |json, key| match RocJson.get(json, key) { Ok(_) => Bool.True Err(_) => Bool.False }
string_value = |json| match RocJson.as_string(json) { Ok(value) => value Err(_) => "" }
string_field = |json, key| string_value(field(json, key))
bool_field = |json, key| match RocJson.as_bool(field(json, key)) { Ok(value) => value Err(_) => Bool.False }
has_numeric_field = |json, key| match RocJson.as_number(field(json, key)) {
    Ok(text) => match U64.from_str(text) { Ok(_) => Bool.True Err(_) => Bool.False }
    Err(_) => Bool.False
}
has_array_field = |json, key| match RocJson.as_array(field(json, key)) { Ok(_) => Bool.True Err(_) => Bool.False }
number_value = |json| match RocJson.as_number(json) { Ok(text) => match U64.from_str(text) { Ok(n) => n Err(_) => 0 } Err(_) => 0 }
number_field = |json, key| number_value(field(json, key))
strings_field = |json, key| match RocJson.as_array(field(json, key)) { Ok(values) => List.map(values, string_value) Err(_) => [] }

# --- tests -------------------------------------------------------------------------

play : U64, List(Str) -> Model
play = |seed, commands| List.fold(commands, init(seed), |m, command| update(m, 0, command))

## Every cell of the hidden shading, shaded in reading order.
solve_commands : Model -> List(Str)
solve_commands = |model| List.map(List.keep_if(all_cells, |c| List.get(model.shade, c) ?? Bool.False), |c| "shade ${cell_name(c)}")

digit_text : Model -> Str
digit_text = |model| Str.join_with(List.map(model.digits, |d| d.to_str()), "")

shade_text : Model -> Str
shade_text = |model| Str.join_with(List.map(model.shade, |s| if s { "#" } else { "." }), "")

## List.set reports an index out of range; every index here is in range.
set_at : List(a), U64, a -> List(a)
set_at = |items, index, item| List.set(items, index, item) ?? items

expect digit_text(init(0)) == "3137562152533375114632753146721635554345716312752"
expect shade_text(init(0)) == "..#.....#..#.#..#..#........#.#..#..#..#........#"
expect digit_text(init(7)) == "6371514167745244327672234657742231662471333755241"
expect shade_text(init(7)) == "#.#..#....#....#....##.#..#....#....#...#....#..."

# Every seeded puzzle solves: shading its hidden cells wins.
expect List.all(List.map_with_index(List.repeat(0, 12), |_zero, i| i * 7919), |seed| {
    m = init(seed)
    play(seed, solve_commands(m)).won
})

expect hash(init(0)) == 2704935493458550918 and status_line(init(0)) == "Shaded 0 · Repeats 30 · Touching 0 · White parts 1 · Moves 0"

expect {
    m = play(0, solve_commands(init(0)))
    m.won and m.moves == 12 and m.message == "Solved in 12 moves." and hash(m) == 7418781990282784655 and List.len(m.history) == 12 and update(m, 0, "keep a1") == m and update(m, 0, "undo") == m
}

expect {
    click = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":6,\"y\":3}"
    m = play(0, ["b3", "b3", "shade a1", "keep a2", "undo", "clear a1", click])
    m.history == ["shade B3", "keep B3", "shade A1", "keep A2", "undo", "clear A1", "shade C2"] and m.message == "C2 is shaded." and hash(m) == 12050084352554397665
}

expect {
    m = play(0, ["shade a2", "shade b1", "shade f6", "shade f7"])
    touching(m) == 1 and white_parts(m) == 2 and shaded_count(m) == 4 and repeats(m) == 30 and hash(m) == 14239470219650648327 and !m.won
}

expect {
    m = play(0, ["new"])
    m.puzzle == 8748534153485358512 and digit_text(m) == "1273143763451267656362543376641752511217645472162" and shade_text(m) == "..#.#.#.......#...#.#...#....#..#..#..#.#.......#" and hash(m) == 18020022201095432539 and m.history == ["new"] and update(m, 0, "reset") == init(0)
}

expect {
    rows = grid_lines(play(0, ["shade b3", "keep a2"]))
    rows == ["    1 2 3 4 5 6 7", "A  !3o1!3 7!5!6!2", "B   1!5#2!5!3!3!3", "C  !7!5!1!1 4!6!3", "D   2 7 5 3 1 4 6", "E  !7 2!1 6!3!5!5", "F  !5!4!3!4!5 7 1", "G   6 3!1!2 7!5!2"]
}

# The public records never carry the hidden shading.
expect {
    text = records(init(0))
    !Str.contains(text, shade_text(init(0))) and Str.contains(text, "\"cells\":\".................................................\"")
}

# Snapshots replay to the same grid and refuse tampering.
expect {
    m = play(3, ["shade a1", "b2", "b2", "undo", "new", "d4", "keep e5"])
    text = snapshot(m)
    forged = encode(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("3") },
        { key: "history", value: RocJson.Array(List.map(m.history, |step| RocJson.String(step))) },
        { key: "hash", value: RocJson.String("1") },
    ]))
    m.history == ["shade A1", "shade B2", "keep B2", "undo", "new", "shade D4", "keep E5"] and hash(m) == 2933067739660022559 and restore(text) == m and restore(forged) == init(0) and restore("{}") == init(0)
}

# Rejected commands leave the model exactly as it was.
expect {
    m = init(0)
    List.all(["", "h1", "a8", "shade", "paint a1", "shade a1 b1", "undo", "reset", "fly", "clear a1", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":2,\"y\":1}"], |bad| update(m, 0, bad) == m)
}
