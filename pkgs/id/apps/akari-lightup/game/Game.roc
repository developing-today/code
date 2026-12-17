import lib.RocJson

# Akari (Light Up): a seeded 7x7 lighting puzzle. The seed scatters walls in a
# symmetric pattern, lights the board with bulbs placed in a shuffled order and
# numbers every wall with its count of neighbouring bulbs. A solver counts the
# answers and the next number in the seed's chain is tried until a puzzle has
# exactly one. The player wins when every white cell is lit, no bulb shines on
# another and every wall touches its number of bulbs.

Puzzle : {
    number : U64,
    black : List(Bool),
    clues : List(U8),
    rays : List(List(U64)),
    bulbs : List(Bool),
}

Undo : { cell : U64, mark : U8 }

Command : [
    Reset,
    NewPuzzle,
    SetMark(U64, U8),
    Toggle(U64),
    UndoLast,
    Invalid,
]

Model : {
    seed : U64,
    puzzle : U64,
    black : List(Bool),
    clues : List(U8),
    rays : List(List(U64)),
    bulbs : List(Bool),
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
help_line = "bulb B3, mark B3 or clear B3 sets a cell, B3 alone toggles a bulb, undo, new, reset"

intro : Str
intro = "Light every white cell: bulbs shine along rows and columns to the walls, never on another bulb, and each wall's number counts its bulbs."

all_cells : List(U64)
all_cells = List.map_with_index(List.repeat(0, cell_count), |_zero, i| i)

# --- the puzzle ------------------------------------------------------------------

init : U64 -> Model
init = |seed| puzzle_model(seed, seed)

puzzle_model : U64, U64 -> Model
puzzle_model = |seed, wanted| {
    made = unique_puzzle(wanted, 0)
    {
        seed: seed,
        puzzle: made.number,
        black: made.black,
        clues: made.clues,
        rays: made.rays,
        bulbs: made.bulbs,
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

## One step right (0), down (1), left (2) or up (3), or no_cell off the grid.
step : U64, U8 -> U64
step = |c, dir| {
    x = c % side
    y = c / side
    if dir == 0 {
        if x + 1 < side { c + 1 } else { no_cell }
    } else if dir == 1 {
        if y + 1 < side { c + side } else { no_cell }
    } else if dir == 2 {
        if x > 0 { c - 1 } else { no_cell }
    } else if y > 0 {
        c - side
    } else {
        no_cell
    }
}

walk : List(Bool), U64, U8, List(U64) -> List(U64)
walk = |black, c, dir, acc| {
    next = step(c, dir)
    if next == no_cell or (List.get(black, next) ?? Bool.True) { acc } else { walk(black, next, dir, List.append(acc, next)) }
}

## The cells a bulb at c lights: right, down, left and up to the walls.
rays_from : List(Bool), U64 -> List(U64)
rays_from = |black, c| List.concat(List.concat(walk(black, c, 0, []), walk(black, c, 1, [])), List.concat(walk(black, c, 2, []), walk(black, c, 3, [])))

## A Fisher-Yates shuffle of 0..n-1 driven by xorshift.
shuffle : U64, U64 -> { order : List(U64), r : U64 }
shuffle = |n, start| {
    steps = List.map_with_index(List.repeat(0, n - 1), |_zero, k| n - 1 - k)
    List.fold(steps, { order: List.map_with_index(List.repeat(0, n), |_zero, i| i), r: start }, |acc, i| {
        r = xorshift(acc.r)
        j = r % (i + 1)
        a = List.get(acc.order, i) ?? 0
        b = List.get(acc.order, j) ?? 0
        { order: set_at(set_at(acc.order, i, b), j, a), r: r }
    })
}

## Walls with a one in four chance, mirrored through the centre; bulbs on each
## still-dark white cell in a shuffled order; every wall numbered.
make_puzzle : U64 -> Puzzle
make_puzzle = |number| {
    walls = List.fold(List.map_with_index(List.repeat(0, 25), |_zero, i| i), { black: List.repeat(Bool.False, cell_count), r: U64.bitwise_xor(number, 7046029254386353131) }, |acc, c| {
        r = xorshift(acc.r)
        if r % 4 == 0 { { black: set_at(set_at(acc.black, c, Bool.True), 48 - c, Bool.True), r: r } } else { { black: acc.black, r: r } }
    })
    black = walls.black
    rays = List.map(all_cells, |c| if List.get(black, c) ?? Bool.True { [] } else { rays_from(black, c) })
    order = shuffle(cell_count, walls.r)
    lighting = List.fold(order.order, { bulbs: List.repeat(Bool.False, cell_count), lit: List.repeat(Bool.False, cell_count) }, |acc, c| {
        dark = !(List.get(black, c) ?? Bool.True) and !(List.get(acc.lit, c) ?? Bool.True)
        if dark {
            shone = List.fold(List.get(rays, c) ?? [], List.set(acc.lit, c, Bool.True), |lit, k| List.set(lit, k, Bool.True))
            { bulbs: set_at(acc.bulbs, c, Bool.True), lit: shone }
        } else {
            acc
        }
    })
    bulbs = lighting.bulbs
    clues = List.map(all_cells, |c| if List.get(black, c) ?? Bool.False { List.count_if(neighbours(c), |n| List.get(bulbs, n) ?? Bool.False).to_u8_wrap() } else { 255 })
    { number: number, black: black, clues: clues, rays: rays, bulbs: bulbs }
}

## Tries the next number in the chain until a puzzle has exactly one answer,
## keeping the fortieth try whatever happens.
unique_puzzle : U64, U64 -> Puzzle
unique_puzzle = |number, tries| {
    made = make_puzzle(number)
    if tries >= 39 or solution_count(made) == 1 { made } else { unique_puzzle(xorshift(number), tries + 1) }
}

## Counts the answers up to two, deciding the white cells in index order as a
## bulb (1) first, then as empty (2).
solution_count : Puzzle -> U64
solution_count = |made| {
    white = List.keep_if(all_cells, |c| !(List.get(made.black, c) ?? Bool.True))
    count_from(made, white, List.repeat(0, cell_count), 0, 0)
}

count_from : Puzzle, List(U64), List(U8), U64, U64 -> U64
count_from = |made, white, state, i, found| {
    if found >= 2 {
        found
    } else {
        match List.get(white, i) {
            Err(_) => found + 1
            Ok(c) => {
                seen = List.any(List.get(made.rays, c) ?? [], |k| (List.get(state, k) ?? 0) == 1)
                with_bulb =
                    if seen {
                        found
                    } else {
                        lit_state = set_at(state, c, 1)
                        if feasible(made, white, lit_state, i + 1) { count_from(made, white, lit_state, i + 1, found) } else { found }
                    }
                empty_state = set_at(state, c, 2)
                if feasible(made, white, empty_state, i + 1) { count_from(made, white, empty_state, i + 1, with_bulb) } else { with_bulb }
            }
        }
    }
}

## No wall has too many or too few possible bulbs, and every cell decided
## empty is lit or can still be lit by an undecided cell in its rays.
feasible : Puzzle, List(U64), List(U8), U64 -> Bool
feasible = |made, white, state, decided| {
    walls_ok = List.all(all_cells, |c| {
        if List.get(made.black, c) ?? Bool.False {
            around = List.keep_if(neighbours(c), |n| !(List.get(made.black, n) ?? Bool.True))
            bulbs = List.count_if(around, |n| (List.get(state, n) ?? 0) == 1)
            open = List.count_if(around, |n| (List.get(state, n) ?? 0) == 0)
            clue = (List.get(made.clues, c) ?? 0).to_u64()
            bulbs <= clue and bulbs + open >= clue
        } else {
            Bool.True
        }
    })
    walls_ok and List.all(List.take_first(white, decided), |c| {
        if (List.get(state, c) ?? 0) == 2 {
            List.any(List.get(made.rays, c) ?? [], |k| (List.get(state, k) ?? 0) != 2)
        } else {
            Bool.True
        }
    })
}

# --- the player's grid -------------------------------------------------------------

mark_at : Model, U64 -> U8
mark_at = |model, c| List.get(model.marks, c) ?? 0

is_wall : Model, U64 -> Bool
is_wall = |model, c| List.get(model.black, c) ?? Bool.False

is_bulb : Model, U64 -> Bool
is_bulb = |model, c| mark_at(model, c) == 1

rays_of : Model, U64 -> List(U64)
rays_of = |model, c| List.get(model.rays, c) ?? []

is_lit : Model, U64 -> Bool
is_lit = |model, c| !is_wall(model, c) and (is_bulb(model, c) or List.any(rays_of(model, c), |k| is_bulb(model, k)))

glares : Model, U64 -> Bool
glares = |model, c| is_bulb(model, c) and List.any(rays_of(model, c), |k| is_bulb(model, k))

white_count : Model -> U64
white_count = |model| List.count_if(model.black, |b| !b)

lit_count : Model -> U64
lit_count = |model| List.count_if(all_cells, |c| is_lit(model, c))

glare_count : Model -> U64
glare_count = |model| List.count_if(all_cells, |c| glares(model, c))

wall_cells : Model -> List(U64)
wall_cells = |model| List.keep_if(all_cells, |c| is_wall(model, c))

clue_at : Model, U64 -> U8
clue_at = |model, c| List.get(model.clues, c) ?? 0

walls_right : Model -> U64
walls_right = |model| List.count_if(wall_cells(model), |c| List.count_if(neighbours(c), |n| is_bulb(model, n)) == clue_at(model, c).to_u64())

solved : Model -> Bool
solved = |model| lit_count(model) == white_count(model) and glare_count(model) == 0 and walls_right(model) == List.len(wall_cells(model))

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
    SetMark(cell, mark) => set_mark(model, cell, mark)
    Toggle(cell) => {
        mark = if is_bulb(model, cell) { 0 } else { 1 }
        set_mark(model, cell, mark)
    }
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

## Sets a white cell to empty (0), a bulb (1) or a no-bulb mark (2), unless the
## puzzle is solved or the cell already holds that mark.
set_mark : Model, U64, U8 -> Model
set_mark = |model, cell, mark| {
    old = mark_at(model, cell)
    if model.won or is_wall(model, cell) or old == mark {
        model
    } else {
        marked = { ..model, marks: set_at(model.marks, cell, mark), undo: List.append(model.undo, { cell: cell, mark: old }), moves: model.moves + 1 }
        name = cell_name(cell)
        if solved(marked) {
            { ..marked, won: Bool.True, message: "Solved in ${marked.moves.to_str()} moves." }
        } else if mark == 1 and glares(marked, cell) {
            { ..marked, message: "The bulb at ${name} shines on another bulb." }
        } else if mark == 1 {
            { ..marked, message: "Bulb at ${name}." }
        } else if mark == 2 {
            { ..marked, message: "${name} is marked as no bulb." }
        } else {
            { ..marked, message: "Cleared ${name}." }
        }
    }
}

mark_word : U8 -> Str
mark_word = |mark| if mark == 1 { "bulb" } else if mark == 2 { "mark" } else { "clear" }

canonical : Model, Command -> Str
canonical = |next, command| match command {
    Reset => "reset"
    NewPuzzle => "new"
    SetMark(cell, _mark) => "${mark_word(mark_at(next, cell))} ${cell_name(cell)}"
    Toggle(cell) => "${mark_word(mark_at(next, cell))} ${cell_name(cell)}"
    UndoLast => "undo"
    Invalid => ""
}

## clear, bulb or mark as 0, 1 or 2, and 3 for any other word.
mark_code : Str -> U8
mark_code = |word| if word == "clear" { 0 } else if word == "bulb" { 1 } else if word == "mark" { 2 } else { 3 }


cell_char : Model, U64 -> Str
cell_char = |model, c| {
    mark = mark_at(model, c)
    if is_wall(model, c) {
        clue_at(model, c).to_str()
    } else if mark == 1 and glares(model, c) {
        "!"
    } else if mark == 1 {
        "@"
    } else if mark == 2 {
        "x"
    } else if is_lit(model, c) {
        "+"
    } else {
        "."
    }
}

wall_texts : Model -> List(Str)
wall_texts = |model| List.map(wall_cells(model), |c| "${cell_name(c)} ${clue_at(model, c).to_str()}")

view : Model -> Str
view = |model| {
    state = if model.won { "solved" } else { "solving" }
    title = "AKARI 7x7  seed=${model.seed.to_str()}  puzzle ${model.puzzle.to_str()}  ${state}"
    status = "Lit ${lit_count(model).to_str()}/${white_count(model).to_str()} · Glare ${glare_count(model).to_str()} · Walls right ${walls_right(model).to_str()}/${List.len(wall_cells(model)).to_str()} · Moves ${model.moves.to_str()}"
    "${title}\n${Str.join_with(grid_lines(model), "\n")}\n${status}\n${model.message}\n${help_line}"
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

## Public records hold the walls and the player's marks, never the answer.
records : Model -> Str
records = |model| {
    outcome = if model.won { "won" } else { "in_progress" }
    cells = Str.join_with(List.map(all_cells, |c| cell_char(model, c)), "")
    encode(RocJson.Object([
        { key: "app_id", value: RocJson.String("akari-lightup") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "puzzle", value: RocJson.String(model.puzzle.to_str()) },
        { key: "walls", value: RocJson.Array(List.map(wall_texts(model), |t| RocJson.String(t))) },
        { key: "cells", value: RocJson.String(cells) },
        { key: "lit", value: RocJson.Number(lit_count(model).to_str()) },
        { key: "white", value: RocJson.Number(white_count(model).to_str()) },
        { key: "glare", value: RocJson.Number(glare_count(model).to_str()) },
        { key: "walls_right", value: RocJson.Number(walls_right(model).to_str()) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "board", value: RocJson.String(Str.join_with(grid_lines(model), "\n")) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "history_length", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("akari-lightup") },
            { key: "result_kind", value: RocJson.String("puzzle") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome) },
            { key: "summary", value: RocJson.String("${lit_count(model).to_str()} of ${white_count(model).to_str()} cells lit, ${model.moves.to_str()} moves") },
        ]) },
    ]))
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
            Toggle(parse_cell(first))
        } else if count == 2 and mark_code(first) <= 2 and parse_cell(second) != no_cell {
            SetMark(parse_cell(second), mark_code(first))
        } else {
            Invalid
        }
    }
}

## A primary click on a cell of the text view toggles a bulb there.
event : Str -> Command
event = |raw| match RocJson.decode(raw) {
    Ok(doc) => {
        valid = string_field(doc, "type") == "pointer" and string_field(doc, "event") == "release" and string_field(doc, "button") == "primary" and bool_field(doc, "is_click") and has_numeric_field(doc, "x") and has_numeric_field(doc, "y")
        x = number_field(doc, "x")
        y = number_field(doc, "y")
        if valid and x >= 4 and y >= 1 and (x - 4) / 2 < side and y - 1 < side {
            Toggle((y - 1) * side + (x - 4) / 2)
        } else {
            Invalid
        }
    }
    Err(_) => Invalid
}

grid_lines : Model -> List(Str)
grid_lines = |model| {
    columns = List.map_with_index(List.repeat(0, side), |_zero, i| i)
    header = "   ${Str.join_with(List.map(columns, |col| " ${(col + 1).to_str()}"), "")}"
    rows = List.map(columns, |row| {
        letter = bytes_to_str([(65 + row).to_u8_wrap()], "?")
        "${letter}  ${Str.join_with(List.map(columns, |col| " ${cell_char(model, row * side + col)}"), "")}"
    })
    List.concat([header], rows)
}

## Canonical complete state: the seed and every accepted command, plus the
## hash, which must agree with a replay of the commands.
snapshot : Model -> Str
snapshot = |model| encode(RocJson.Object([
    { key: "version", value: RocJson.Number("1") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "history", value: RocJson.Array(List.map(model.history, |line| RocJson.String(line))) },
    { key: "hash", value: RocJson.String(hash(model).to_str()) },
]))

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        fields_valid = List.all(["version", "seed", "history", "hash"], |key| has_field(doc, key))
        numbers_valid = has_numeric_field(doc, "version") and has_numeric_field(doc, "seed")
        history = strings_field(doc, "history")
        replay = List.fold(history, { model: init(number_field(doc, "seed")), ok: Bool.True }, |acc, line| {
            next = update(acc.model, 0, line)
            { model: next, ok: acc.ok and next != acc.model }
        })
        rebuilt = replay.model
        valid = fields_valid and numbers_valid and has_array_field(doc, "history") and number_field(doc, "version") == 1 and replay.ok and rebuilt.history == history and hash(rebuilt).to_str() == string_field(doc, "hash")
        if valid { rebuilt } else { init(0) }
    }
    Err(_) => init(0)
}

# --- small helpers -------------------------------------------------------------------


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

## Every bulb of the hidden answer placed in reading order.
solve_commands : Model -> List(Str)
solve_commands = |model| List.map(List.keep_if(all_cells, |c| List.get(model.bulbs, c) ?? Bool.False), |c| "bulb ${cell_name(c)}")

answer_text : Model -> Str
answer_text = |model| Str.join_with(List.map(model.bulbs, |b| if b { "@" } else { "." }), "")


## List.set reports an index out of range; every index here is in range.
set_at : List(a), U64, a -> List(a)
set_at = |items, index, item| List.set(items, index, item) ?? items

expect {
    m = init(0)
    m.puzzle == 8748534153485358512 and wall_texts(m) == ["A2 0", "A4 0", "A5 1", "A7 1", "B7 0", "C4 2", "C6 1", "D3 3", "D5 2", "E2 3", "E4 2", "F1 1", "G1 1", "G3 1", "G4 0", "G6 0"] and answer_text(m) == ".....@...@........@...@.@..@@.@..@.....@...@....."
}

expect {
    m = init(7)
    m.puzzle == 7 and wall_texts(m) == ["A2 1", "A3 1", "B5 3", "C1 0", "C3 1", "E5 0", "E7 2", "F3 2", "G5 1", "G6 0"] and answer_text(m) == "@...@....@..@.....@........@..@.....@....@...@..."
}

# The first try for seed 0 has two answers, so the chain moves on; the kept
# puzzles have exactly one, and placing the answer's bulbs wins.
expect solution_count(make_puzzle(0)) == 2
expect List.all(List.map_with_index(List.repeat(0, 8), |_zero, i| i * 7919), |seed| {
    m = init(seed)
    made = { number: m.puzzle, black: m.black, clues: m.clues, rays: m.rays, bulbs: m.bulbs }
    solution_count(made) == 1 and play(seed, solve_commands(m)).won
})

expect hash(init(0)) == 18020022201095432539

expect {
    m = play(0, solve_commands(init(0)))
    m.won and m.moves == 11 and m.message == "Solved in 11 moves." and hash(m) == 12344094889902994748 and List.len(m.history) == 11 and update(m, 0, "mark a1") == m and update(m, 0, "undo") == m
}

expect {
    click = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":6,\"y\":3}"
    m = play(0, ["b3", "b3", "mark a1", "bulb a2", "undo", "clear a1", click])
    m.history == ["bulb B3", "clear B3", "mark A1", "undo", "bulb C2"] and m.message == "Bulb at C2." and hash(m) == 4942409421829827757 and lit_count(m) == 5
}

expect {
    m = play(0, ["bulb a1", "bulb c1", "mark b1"])
    glare_count(m) == 2 and lit_count(m) == 7 and m.message == "B1 is marked as no bulb." and hash(m) == 9242550192108437378 and grid_lines(m) == ["    1 2 3 4 5 6 7", "A   ! 0 . 0 1 . 1", "B   x . . . . . 0", "C   ! + + 2 . 1 .", "D   + . 3 . 2 . .", "E   + 3 . 2 . . .", "F   1 . . . . . .", "G   1 . 1 0 . 0 ."]
}

expect {
    m = play(0, ["bulb a1", "bulb c1"])
    m.message == "The bulb at C1 shines on another bulb."
}

expect {
    m = play(0, ["new"])
    m.puzzle == 3040900993826735515 and wall_texts(m) == ["A1 1", "A5 0", "B1 1", "B3 0", "C4 0", "C7 3", "D2 1", "D6 2", "E1 0", "E4 1", "F5 2", "F7 1", "G3 1", "G7 0"] and answer_text(m) == ".@...........@@....@...@...@....@...@...@.@..@..." and hash(m) == 17227544844449740936 and m.history == ["new"] and update(m, 0, "reset") == init(0)
}

# Snapshots replay to the same grid and refuse tampering.
expect {
    m = play(3, ["bulb a1", "b2", "b2", "undo", "new", "d4", "mark e5"])
    text = snapshot(m)
    forged = encode(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("3") },
        { key: "history", value: RocJson.Array(List.map(m.history, |step_text| RocJson.String(step_text))) },
        { key: "hash", value: RocJson.String("1") },
    ]))
    m.history == ["bulb A1", "bulb B2", "clear B2", "undo", "new", "bulb D4", "mark E5"] and hash(m) == 2933067739660022559 and restore(text) == m and restore(forged) == init(0) and restore("{}") == init(0)
}

# Rejected commands leave the model exactly as it was.
expect {
    m = init(0)
    List.all(["", "h1", "a8", "a2", "bulb a2", "clear a1", "bulb", "lamp a1", "bulb a1 b1", "undo", "reset", "fly", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":3,\"y\":1}"], |bad| update(m, 0, bad) == m)
}
