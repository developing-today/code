import lib.RocJson

# Hashi Bridges: a seeded 7x7 Hashiwokakero. The seed grows a network of
# islands, each new island one to four empty cells from an old one along a row
# or column, joined by one or two bridges, then adds a few more bridges between
# neighbouring islands where no bridge would cross. Each island shows how many
# bridges its network gave it. The player wins with any set of bridges that
# meets every number, crosses nowhere and links all the islands, whatever the
# hidden network says.

Undo : { from : U64, dir : U64, n : U64 }

Command : [
    Reset,
    NewPuzzle,
    Pick(U64),
    Choose(U64),
    Deselect,
    Cycle(U64, U64),
    SetBridge(U64, U64, U64),
    UndoLast,
    Invalid,
]

Model : {
    seed : U64,
    puzzle : U64,
    numbers : List(U64),
    answer_right : List(U64),
    answer_down : List(U64),
    right : List(U64),
    down : List(U64),
    selected : U64,
    undo : List(Undo),
    moves : U64,
    won : Bool,
    message : Str,
    history : List(Str),
}

Slot : { from : U64, dir : U64, to : U64 }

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
help_line = "A1 then A5 (or a click on each) cycles a bridge, bridge A1 A5 2, clear A1 A5, select A1, deselect, undo, new, reset"

intro : Str
intro = "Join the islands with bridges in rows and columns, at most two between a pair and never crossing, so each island has its number of bridges and every island links up."

count_to : U64 -> List(U64)
count_to = |n| List.map_with_index(List.repeat(0, n), |_zero, i| i)

all_cells : List(U64)
all_cells = count_to(cell_count)

lines : List(U64)
lines = count_to(side)

# --- the network -----------------------------------------------------------------

init : U64 -> Model
init = |seed| puzzle_model(seed, seed)

puzzle_model : U64, U64 -> Model
puzzle_model = |seed, puzzle| {
    made = generate(puzzle)
    {
        seed: seed,
        puzzle: puzzle,
        numbers: made.numbers,
        answer_right: made.right,
        answer_down: made.down,
        right: List.repeat(0, cell_count),
        down: List.repeat(0, cell_count),
        selected: no_cell,
        undo: [],
        moves: 0,
        won: Bool.False,
        message: intro,
        history: [],
    }
}

at = |items, index| List.get(items, index) ?? 0

is_island : List(Bool), U64 -> Bool
is_island = |isl, c| List.get(isl, c) ?? Bool.False

## The cell one step from c in direction dir (0 right, 1 down, 2 left, 3 up),
## or no_cell off the grid.
step : U64, U64 -> U64
step = |c, dir| {
    x = c % side
    y = c / side
    if c >= cell_count {
        no_cell
    } else if dir == 0 {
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

## The cells from c stepping len times in dir, ending at no_cell if the walk
## leaves the grid.
path : U64, U64, U64 -> List(U64)
path = |c, dir, len| {
    out = List.fold(count_to(len), { at: c, cells: [] }, |acc, _i| {
        n = step(acc.at, dir)
        { at: n, cells: List.append(acc.cells, n) }
    })
    out.cells
}

## The nearest island from c in direction dir, or no_cell.
next_island : List(Bool), U64, U64 -> U64
next_island = |isl, c, dir| {
    n = step(c, dir)
    if n == no_cell or is_island(isl, n) { n } else { next_island(isl, n, dir) }
}

## The cells strictly between a and its neighbour b to the right (dir 0) or below (dir 1).
between : U64, U64, U64 -> List(U64)
between = |a, b, dir| {
    gap = if dir == 0 { 1 } else { side }
    if b == no_cell or b <= a + gap {
        []
    } else {
        List.map(count_to((b - a) / gap - 1), |i| a + (i + 1) * gap)
    }
}

## 0 free, 1 under a horizontal bridge, 2 under a vertical one.
occupied : List(Bool), List(U64), List(U64) -> List(U8)
occupied = |isl, right, down| List.fold(all_cells, List.repeat(0, cell_count), |occ, c| {
    if !is_island(isl, c) {
        occ
    } else {
        across = if at(right, c) > 0 { List.fold(between(c, next_island(isl, c, 0), 0), occ, |o, k| set_at(o, k, 1)) } else { occ }
        if at(down, c) > 0 { List.fold(between(c, next_island(isl, c, 1), 1), across, |o, k| set_at(o, k, 2)) } else { across }
    }
})

add_at : List(U64), U64, U64 -> List(U64)
add_at = |items, index, amount| set_at(items, index, at(items, index) + amount)

degrees : List(Bool), List(U64), List(U64) -> List(U64)
degrees = |isl, right, down| List.fold(all_cells, List.repeat(0, cell_count), |deg, c| {
    if !is_island(isl, c) {
        deg
    } else {
        r = at(right, c)
        d = at(down, c)
        across = if r > 0 { add_at(add_at(deg, c, r), next_island(isl, c, 0), r) } else { deg }
        if d > 0 { add_at(add_at(across, c, d), next_island(isl, c, 1), d) } else { across }
    }
})

## The islands that c reaches over one bridge.
linked : List(Bool), List(U64), List(U64), U64 -> List(U64)
linked = |isl, right, down, c| {
    to_right = if at(right, c) > 0 { [next_island(isl, c, 0)] } else { [] }
    to_down = if at(down, c) > 0 { [next_island(isl, c, 1)] } else { [] }
    left = next_island(isl, c, 2)
    up = next_island(isl, c, 3)
    from_left = if left != no_cell and at(right, left) > 0 { [left] } else { [] }
    from_up = if up != no_cell and at(down, up) > 0 { [up] } else { [] }
    List.concat(List.concat(to_right, to_down), List.concat(from_left, from_up))
}

spread : List(U64), List(Bool), (U64 -> List(U64)) -> List(Bool)
spread = |frontier, seen, links| {
    if List.len(frontier) == 0 {
        seen
    } else {
        out = List.fold(frontier, { seen: seen, next: [] }, |acc, c|
            List.fold(links(c), acc, |a, n| {
                fresh = !(List.get(a.seen, n) ?? Bool.True)
                grown = { seen: set_at(a.seen, n, Bool.True), next: List.append(a.next, n) }
                if fresh { grown } else { a }
            }))
        spread(out.next, out.seen, links)
    }
}

## How many separate pieces the islands form through bridges.
pieces : List(Bool), List(U64), List(U64) -> U64
pieces = |isl, right, down| {
    out = List.fold(all_cells, { seen: List.repeat(Bool.False, cell_count), count: 0 }, |acc, c| {
        if is_island(isl, c) and !(List.get(acc.seen, c) ?? Bool.True) {
            grown = spread([c], set_at(acc.seen, c, Bool.True), |k| linked(isl, right, down, k))
            { seen: grown, count: acc.count + 1 }
        } else {
            acc
        }
    })
    out.count
}

Grow : { isl : List(Bool), right : List(U64), down : List(U64), count : U64, r : U64 }

generate : U64 -> { numbers : List(U64), right : List(U64), down : List(U64) }
generate = |puzzle| {
    r1 = xorshift(U64.bitwise_xor(puzzle, 11400714819323198485))
    target = 8 + r1 % 5
    r2 = xorshift(r1)
    start = { isl: set_at(List.repeat(Bool.False, cell_count), r2 % cell_count, Bool.True), right: List.repeat(0, cell_count), down: List.repeat(0, cell_count), count: 1, r: r2 }
    grown = List.fold(count_to(200), start, |acc, _k| grow(acc, target))
    extra = List.fold(all_cells, grown, |acc, c| List.fold([0, 1], acc, |a, dir| loop_bridge(a, c, dir)))
    deg = degrees(extra.isl, extra.right, extra.down)
    numbers = List.map(all_cells, |c| if is_island(extra.isl, c) { at(deg, c) } else { 0 })
    { numbers: numbers, right: extra.right, down: extra.down }
}

## One try at a new island: from a random island, a random direction and
## distance, joined by one or two bridges when the way is clear.
grow : Grow, U64 -> Grow
grow = |acc, target| {
    if acc.count >= target {
        acc
    } else {
        islands = List.keep_if(all_cells, |c| is_island(acc.isl, c))
        ra = xorshift(acc.r)
        a = at(islands, ra % List.len(islands))
        rd = xorshift(ra)
        dir = rd % 4
        rl = xorshift(rd)
        len = 2 + rl % 4
        rn = xorshift(rl)
        n = 1 + rn % 2
        cells = path(a, dir, len)
        occ = occupied(acc.isl, acc.right, acc.down)
        blocked = List.any(cells, |c| c == no_cell or is_island(acc.isl, c) or (List.get(occ, c) ?? 0) > 0)
        if blocked {
            { ..acc, r: rn }
        } else {
            b = List.last(cells) ?? no_cell
            isl = set_at(acc.isl, b, Bool.True)
            right = if dir == 0 { set_at(acc.right, a, n) } else if dir == 2 { set_at(acc.right, b, n) } else { acc.right }
            down = if dir == 1 { set_at(acc.down, a, n) } else if dir == 3 { set_at(acc.down, b, n) } else { acc.down }
            { isl: isl, right: right, down: down, count: acc.count + 1, r: rn }
        }
    }
}

## Sometimes adds a bridge from island c to its neighbour right or below when
## none is there and it would cross nothing.
loop_bridge : Grow, U64, U64 -> Grow
loop_bridge = |acc, c, dir| {
    if !is_island(acc.isl, c) {
        acc
    } else {
        r = xorshift(acc.r)
        roll = r % 6
        nb = next_island(acc.isl, c, dir)
        have = if dir == 0 { at(acc.right, c) } else { at(acc.down, c) }
        occ = occupied(acc.isl, acc.right, acc.down)
        crossing = List.any(between(c, nb, dir), |k| (List.get(occ, k) ?? 0) > 0)
        if roll >= 2 or nb == no_cell or have > 0 or crossing {
            { ..acc, r: r }
        } else if dir == 0 {
            { ..acc, right: set_at(acc.right, c, roll + 1), r: r }
        } else {
            { ..acc, down: set_at(acc.down, c, roll + 1), r: r }
        }
    }
}

# --- the player's bridges ------------------------------------------------------------

islands_of : Model -> List(Bool)
islands_of = |model| List.map(model.numbers, |v| v > 0)

degrees_of : Model -> List(U64)
degrees_of = |model| degrees(islands_of(model), model.right, model.down)

island_count : Model -> U64
island_count = |model| List.count_if(model.numbers, |v| v > 0)

done_count : Model -> U64
done_count = |model| {
    deg = degrees_of(model)
    List.count_if(all_cells, |c| at(model.numbers, c) > 0 and at(deg, c) == at(model.numbers, c))
}

bridge_count : Model -> U64
bridge_count = |model| List.fold(List.concat(model.right, model.down), 0, |sum, n| sum + n)

pieces_of : Model -> U64
pieces_of = |model| pieces(islands_of(model), model.right, model.down)

solved : Model -> Bool
solved = |model| done_count(model) == island_count(model) and pieces_of(model) == 1

## The bridge slot joining a and b, read from the lower-numbered one, or to
## equal to no_cell when they are not neighbouring islands.
slot : Model, U64, U64 -> Slot
slot = |model, a, b| {
    lo = if a < b { a } else { b }
    hi = if a < b { b } else { a }
    isl = islands_of(model)
    none = { from: lo, dir: 0, to: no_cell }
    if lo == hi or !is_island(isl, lo) or !is_island(isl, hi) {
        none
    } else if next_island(isl, lo, 0) == hi and lo / side == hi / side {
        { from: lo, dir: 0, to: hi }
    } else if next_island(isl, lo, 1) == hi {
        { from: lo, dir: 1, to: hi }
    } else {
        none
    }
}

bridge_at : Model, Slot -> U64
bridge_at = |model, s| if s.dir == 0 { at(model.right, s.from) } else { at(model.down, s.from) }

set_bridge : Model, Slot, U64 -> Model
set_bridge = |model, s, n| {
    old = bridge_at(model, s)
    occ = occupied(islands_of(model), model.right, model.down)
    crossing = n > 0 and List.any(between(s.from, s.to, s.dir), |k| {
        o = List.get(occ, k) ?? 0
        o > 0 and o.to_u64() != s.dir + 1
    })
    if model.won or s.to == no_cell or n > 2 or n == old or crossing {
        model
    } else {
        right = if s.dir == 0 { set_at(model.right, s.from, n) } else { model.right }
        down = if s.dir == 1 { set_at(model.down, s.from, n) } else { model.down }
        placed = { ..model, right: right, down: down, selected: no_cell, undo: List.append(model.undo, { from: s.from, dir: s.dir, n: old }), moves: model.moves + 1 }
        word = if n == 0 { "no bridge" } else if n == 1 { "1 bridge" } else { "2 bridges" }
        if solved(placed) {
            { ..placed, won: Bool.True, message: "Solved in ${placed.moves.to_str()} moves." }
        } else {
            { ..placed, message: "${cell_name(s.from)} to ${cell_name(s.to)} now has ${word}." }
        }
    }
}

choose : Model, U64 -> Model
choose = |model, c| {
    if model.won or at(model.numbers, c) == 0 or model.selected == c {
        model
    } else {
        { ..model, selected: c, message: "${cell_name(c)} selected." }
    }
}

deselect : Model -> Model
deselect = |model| if model.won or model.selected == no_cell { model } else { { ..model, selected: no_cell, message: "Selection cleared." } }

## A pick selects an island, cycles the bridge to it from the selected island,
## or clears the selection on the same island or open water.
pick : Model, U64 -> Model
pick = |model, c| {
    if model.won {
        model
    } else if model.selected == no_cell {
        choose(model, c)
    } else if model.selected == c or at(model.numbers, c) == 0 {
        deselect(model)
    } else {
        s = slot(model, model.selected, c)
        done = set_bridge(model, s, (bridge_at(model, s) + 1) % 3)
        if done != model { done } else { choose(model, c) }
    }
}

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
            _ => { ..next, history: List.append(model.history, canonical(model, command, next)) }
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
    Pick(c) => pick(model, c)
    Choose(c) => choose(model, c)
    Deselect => deselect(model)
    Cycle(a, b) => {
        s = slot(model, a, b)
        set_bridge(model, s, (bridge_at(model, s) + 1) % 3)
    }
    SetBridge(a, b, n) => set_bridge(model, slot(model, a, b), n)
    UndoLast =>
        if model.won {
            model
        } else {
            match List.last(model.undo) {
                Ok(entry) => {
                    right = if entry.dir == 0 { set_at(model.right, entry.from, entry.n) } else { model.right }
                    down = if entry.dir == 1 { set_at(model.down, entry.from, entry.n) } else { model.down }
                    to = next_island(islands_of(model), entry.from, entry.dir)
                    { ..model, right: right, down: down, selected: no_cell, undo: List.drop_last(model.undo, 1), message: "Undid the change to ${cell_name(entry.from)} to ${cell_name(to)}." }
                }
                Err(_) => model
            }
        }
    Invalid => model
}

## What a command did, in a form that replays the same way from any selection.
canonical : Model, Command, Model -> Str
canonical = |before, command, next| match command {
    NewPuzzle => "new"
    UndoLast => "undo"
    Reset => "reset"
    Invalid => ""
    _ =>
        if next.selected != no_cell and next.selected != before.selected {
            "select ${cell_name(next.selected)}"
        } else if next.moves == before.moves {
            "deselect"
        } else {
            match List.last(next.undo) {
                Ok(entry) => {
                    to = next_island(islands_of(next), entry.from, entry.dir)
                    n = if entry.dir == 0 { at(next.right, entry.from) } else { at(next.down, entry.from) }
                    "bridge ${cell_name(entry.from)} ${cell_name(to)} ${n.to_str()}"
                }
                Err(_) => ""
            }
        }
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

## 0, 1 or 2 as a bridge count, and 3 for any other word.
count_code : Str -> U64
count_code = |word| if word == "0" { 0 } else if word == "1" { 1 } else if word == "2" { 2 } else { 3 }

parse_command : Str -> Command
parse_command = |raw| {
    if Str.count_utf8_bytes(raw) > 200 {
        Invalid
    } else {
        text = lower_ascii(Str.trim(raw))
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        count = List.len(args)
        word = |i| List.get(args, i) ?? ""
        cell = |i| parse_cell(word(i))
        if Str.starts_with(text, "{") {
            event(raw)
        } else if text == "reset" {
            Reset
        } else if text == "new" {
            NewPuzzle
        } else if text == "undo" {
            UndoLast
        } else if text == "deselect" {
            Deselect
        } else if count == 1 and cell(0) != no_cell {
            Pick(cell(0))
        } else if count == 2 and word(0) == "select" and cell(1) != no_cell {
            Choose(cell(1))
        } else if count == 2 and cell(0) != no_cell and cell(1) != no_cell {
            Cycle(cell(0), cell(1))
        } else if count == 3 and word(0) == "clear" and cell(1) != no_cell and cell(2) != no_cell {
            SetBridge(cell(1), cell(2), 0)
        } else if count == 4 and word(0) == "bridge" and cell(1) != no_cell and cell(2) != no_cell and count_code(word(3)) <= 2 {
            SetBridge(cell(1), cell(2), count_code(word(3)))
        } else {
            Invalid
        }
    }
}

## A primary click on a cell of the text view picks it.
event : Str -> Command
event = |raw| match RocJson.decode(raw) {
    Ok(doc) => {
        valid = string_field(doc, "type") == "pointer" and string_field(doc, "event") == "release" and string_field(doc, "button") == "primary" and bool_field(doc, "is_click") and has_numeric_field(doc, "x") and has_numeric_field(doc, "y")
        x = number_field(doc, "x")
        y = number_field(doc, "y")
        if valid and x >= 3 and y >= 1 and (x - 3) / 3 < side and y - 1 < side {
            Pick((y - 1) * side + (x - 3) / 3)
        } else {
            Invalid
        }
    }
    Err(_) => Invalid
}

# --- views and records ---------------------------------------------------------------

## The island that starts the bridge over c, walking back by gap.
bridge_start : Model, U64, U64 -> U64
bridge_start = |model, c, gap| if c < gap or at(model.numbers, c) > 0 { c } else { bridge_start(model, c - gap, gap) }

## Three characters per cell: [n] selected, !n! over its count, (n) met,
## n otherwise; --- or === under a horizontal bridge, | or H under a vertical
## one, and . for open water.
cell_text : Model, U64, List(U8), List(U64) -> Str
cell_text = |model, c, occ, deg| {
    v = at(model.numbers, c)
    o = List.get(occ, c) ?? 0
    if v > 0 {
        d = at(deg, c)
        if model.selected == c { "[${v.to_str()}]" } else if d > v { "!${v.to_str()}!" } else if d == v { "(${v.to_str()})" } else { " ${v.to_str()} " }
    } else if o == 1 {
        if at(model.right, bridge_start(model, c, 1)) == 2 { "===" } else { "---" }
    } else if o == 2 {
        if at(model.down, bridge_start(model, c, side)) == 2 { " H " } else { " | " }
    } else {
        " . "
    }
}

grid_lines : Model -> List(Str)
grid_lines = |model| {
    occ = occupied(islands_of(model), model.right, model.down)
    deg = degrees_of(model)
    header = "   ${Str.join_with(List.map(lines, |col| "  ${(col + 1).to_str()}"), "")}"
    rows = List.map(lines, |row| {
        letter = bytes_to_str([(row + 65).to_u8_wrap()], "?")
        "${letter}  ${Str.join_with(List.map(lines, |col| cell_text(model, row * side + col, occ, deg)), "")}"
    })
    List.concat([header], rows)
}

status_line : Model -> Str
status_line = |model| "Islands done ${done_count(model).to_str()}/${island_count(model).to_str()} · Bridges ${bridge_count(model).to_str()} · Pieces ${pieces_of(model).to_str()} · Moves ${model.moves.to_str()}"

view : Model -> Str
view = |model| {
    state = if model.won { "solved" } else { "solving" }
    title = "HASHI BRIDGES 7x7  seed=${model.seed.to_str()}  puzzle ${model.puzzle.to_str()}  ${state}"
    "${title}\n${Str.join_with(grid_lines(model), "\n")}\n${status_line(model)}\n${model.message}\n${help_line}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

## A deterministic digest of the puzzle, the player's bridges and the selection.
hash : Model -> U64
hash = |model| {
    won_flag = if model.won { 1 } else { 0 }
    words = List.concat(List.concat(model.right, model.down), [model.selected, won_flag])
    List.fold(words, xorshift(U64.bitwise_xor(model.puzzle, 3935559000370003845)), |h, w| xorshift(U64.bitwise_xor(h, w)))
}

number_text : Model -> Str
number_text = |model| Str.join_with(List.map(model.numbers, |n| n.to_str()), "")

bridge_text : List(U64), List(U64) -> Str
bridge_text = |right, down| "${Str.join_with(List.map(right, |n| n.to_str()), "")}/${Str.join_with(List.map(down, |n| n.to_str()), "")}"

## Public records hold the numbers and the player's bridges, never the hidden network.
records : Model -> Str
records = |model| {
    outcome = if model.won { "won" } else { "in_progress" }
    selected = if model.selected == no_cell { "" } else { cell_name(model.selected) }
    encode(RocJson.Object([
        { key: "app_id", value: RocJson.String("hashi-bridges") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "puzzle", value: RocJson.String(model.puzzle.to_str()) },
        { key: "numbers", value: RocJson.String(number_text(model)) },
        { key: "bridges", value: RocJson.String(bridge_text(model.right, model.down)) },
        { key: "selected", value: RocJson.String(selected) },
        { key: "islands", value: RocJson.Number(island_count(model).to_str()) },
        { key: "islands_done", value: RocJson.Number(done_count(model).to_str()) },
        { key: "bridge_count", value: RocJson.Number(bridge_count(model).to_str()) },
        { key: "pieces", value: RocJson.Number(pieces_of(model).to_str()) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "board", value: RocJson.String(Str.join_with(grid_lines(model), "\n")) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "history_length", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("hashi-bridges") },
            { key: "result_kind", value: RocJson.String("puzzle") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome) },
            { key: "summary", value: RocJson.String("${bridge_count(model).to_str()} bridges, ${model.moves.to_str()} moves") },
        ]) },
    ]))
}

## Canonical complete state: the seed and every accepted command, plus the
## hash, which must agree with a replay of the commands.
snapshot : Model -> Str
snapshot = |model| encode(RocJson.Object([
    { key: "version", value: RocJson.Number("1") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "history", value: RocJson.Array(List.map(model.history, |entry| RocJson.String(entry))) },
    { key: "hash", value: RocJson.String(hash(model).to_str()) },
]))

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        fields_valid = List.all(["version", "seed", "history", "hash"], |key| has_field(doc, key))
        numbers_valid = has_numeric_field(doc, "version") and has_numeric_field(doc, "seed")
        history = strings_field(doc, "history")
        replay = List.fold(history, { model: init(number_field(doc, "seed")), ok: Bool.True }, |acc, entry| {
            next = update(acc.model, 0, entry)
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

## Every bridge of the hidden network, set in reading order.
solve_commands : Model -> List(Str)
solve_commands = |model| {
    isl = islands_of(model)
    List.join(List.map(all_cells, |c| {
        r = at(model.answer_right, c)
        d = at(model.answer_down, c)
        across = if r > 0 { ["bridge ${cell_name(c)} ${cell_name(next_island(isl, c, 0))} ${r.to_str()}"] } else { [] }
        below = if d > 0 { ["bridge ${cell_name(c)} ${cell_name(next_island(isl, c, 1))} ${d.to_str()}"] } else { [] }
        List.concat(across, below)
    }))
}

answer_text : Model -> Str
answer_text = |model| bridge_text(model.answer_right, model.answer_down)

## List.set reports an index out of range; out-of-range writes are ignored.
set_at : List(a), U64, a -> List(a)
set_at = |items, index, item| List.set(items, index, item) ?? items

expect number_text(init(0)) == "2000404004020000000003070005002000000000003050003"
expect answer_text(init(0)) == "2000200002000000000002020000000000000000002020000/0000002002000000000001010001001000000000000000000"
expect number_text(init(7)) == "4040040001000000000004070430000000000002000032020"
expect answer_text(init(7)) == "2020000000000000000002020000000000000000000011000/2000020001000000000000020210000000000000000000000"

# Every seeded network solves: setting its hidden bridges wins.
expect List.all([0, 1, 2, 5, 42, 2026, 7919], |seed| play(seed, solve_commands(init(seed))).won)

expect List.map([1, 2, 5, 42, 2026], |seed| island_count(init(seed))) == [11, 8, 11, 11, 7]

expect hash(init(0)) == 12145813144923878291 and status_line(init(0)) == "Islands done 0/12 · Bridges 0 · Pieces 12 · Moves 0"

expect {
    m = play(0, solve_commands(init(0)))
    m.won and m.moves == 13 and m.message == "Solved in 13 moves." and hash(m) == 15977245388242525177 and List.len(m.history) == 13 and update(m, 0, "a1 a5") == m and update(m, 0, "undo") == m and update(m, 0, "a1") == m
}

expect grid_lines(play(0, solve_commands(init(0)))) == ["     1  2  3  4  5  6  7", "A  (2)=========(4)===(4)", "B   .  . (4)===(2) .  H ", "C   .  .  H  .  .  .  H ", "D  (3)===(7)=========(5)", "E   |  . (2) .  .  .  | ", "F   |  .  |  .  .  .  | ", "G  (3)===(5)=========(3)"]

# Picks, clicks, selection and undo replay as canonical commands.
expect {
    click_a1 = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":3,\"y\":1}"
    click_a5 = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":15,\"y\":1}"
    m = play(0, ["a1", "a5", click_a1, click_a5, "a1", "d1", "select d1", "deselect", "a1 a5", "bridge a1 d1 2", "undo", "clear a1 a5", "a1", "b3"])
    m.history == ["select A1", "bridge A1 A5 1", "select A1", "bridge A1 A5 2", "select A1", "bridge A1 D1 1", "select D1", "deselect", "bridge A1 A5 0", "bridge A1 D1 2", "undo", "select A1", "select B3"] and m.message == "B3 selected." and hash(m) == 2424712414301749508 and m.selected == 9 and m.moves == 5
}

# Bridges never cross, and only neighbouring islands join.
expect {
    m = play(0, ["bridge d3 d7 1", "bridge b3 e3 1", "bridge b3 d3 1", "b5 a5", "b5 a5", "b5 a5"])
    m.history == ["bridge D3 D7 1", "bridge B3 D3 1", "bridge A5 B5 1", "bridge A5 B5 2", "bridge A5 B5 0"] and m.message == "A5 to B5 now has no bridge." and hash(m) == 11808642911336894095 and status_line(m) == "Islands done 0/12 · Bridges 2 · Pieces 10 · Moves 5"
}

expect grid_lines(play(0, ["bridge d3 d7 1", "bridge b3 d3 1"])) == ["     1  2  3  4  5  6  7", "A   2  .  .  .  4  .  4 ", "B   .  .  4  .  2  .  . ", "C   .  .  |  .  .  .  . ", "D   3  .  7 --------- 5 ", "E   .  .  2  .  .  .  . ", "F   .  .  .  .  .  .  . ", "G   3  .  5  .  .  .  3 "]

expect {
    m = play(0, ["new"])
    m.puzzle == 8748534153485358512 and number_text(m) == "0000000010000330500200000004000000000300042000010" and answer_text(m) == "0000000010000020200000000000000000000200001000000/0000000000000210100000000002000000000000000000000" and hash(m) == 11982091484113169562 and update(m, 0, "reset") == init(0)
}

# The public records never carry the hidden network.
expect {
    text = records(init(0))
    !Str.contains(text, answer_text(init(0))) and Str.contains(text, "\"numbers\":\"2000404004020000000003070005002000000000003050003\"") and Str.contains(text, "\"pieces\":12")
}

# Snapshots replay to the same bridges and refuse tampering.
expect {
    m = play(3, ["a1", "new", "select a1", "undo"])
    text = snapshot(m)
    forged = encode(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("3") },
        { key: "history", value: RocJson.Array(List.map(m.history, |entry| RocJson.String(entry))) },
        { key: "hash", value: RocJson.String("1") },
    ]))
    full = play(0, ["a1", "a5", "a1 d1", "bridge d3 d7 2", "a1"])
    m.history == ["select A1", "new"] and hash(m) == 12126919310639008335 and restore(text) == m and restore(forged) == init(0) and restore("{}") == init(0) and restore(snapshot(full)) == full
}

# Rejected commands leave the model exactly as it was.
expect {
    m = init(0)
    List.all(["", "h1", "a8", "bridge", "bridge a1 a5 3", "bridge a1 a5", "clear a1 a5", "a1 a2", "a1 d3", "a1 a1", "undo", "reset", "fly", "deselect", "select a2", "b3 g3", "a2", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":2,\"y\":1}"], |bad| update(m, 0, bad) == m)
}
