import lib.RocJson
import lib.Pointer
import rng.Rng
import lib.RocList
import midway.HistorySave

# Nurikabe: a seeded 7x7 island puzzle. The seed grows a hidden layout of
# islands that never touch orthogonally, keeps the sea between them one piece
# and breaks every 2x2 block of sea, then shows each island's size at its first
# cell. The player paints sea cells and wins when the sea is one connected
# piece with no 2x2 block, and every other region holds exactly one number and
# that many cells, whatever the hidden layout says.

Grow : { owner : List(U8), sizes : List(U64) }

Undo : { cell : U64, mark : U8 }

Command : [
    Reset,
    NewPuzzle,
    Mark(U64, U8),
    Cycle(U64),
    UndoLast,
    Hint,
    Invalid,
]

Model : {
    seed : U64,
    puzzle : U64,
    owner : List(U8),
    clues : List(U8),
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

sea_owner : U8
sea_owner = 255

max_island : U64
max_island = 8

help_line : Str
help_line = "sea B3, dot B3 or clear B3 marks a cell, B3 alone cycles it, undo, hint, new, reset\n[Undo] [Hint] [New] [Reset]"

intro : Str
intro = "Paint the sea: each island holds one number and that many cells, the sea is one piece, and no 2x2 block is all sea."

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
        owner: made.owner,
        clues: made.clues,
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
    seen = flood([start], RocList.replace_at(List.repeat(Bool.False, cell_count), start, Bool.True), ok)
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
                if fresh { { seen: RocList.replace_at(a.seen, n, Bool.True), next: List.append(a.next, n) } } else { a }
            }))
        flood(out.next, out.seen, ok)
    }
}

## The top-left cells of the 2x2 blocks that contain a cell.
blocks_of : U64 -> List(U64)
blocks_of = |c| {
    x = c % side
    y = c / side
    here = if x + 1 < side and y + 1 < side { [c] } else { [] }
    left = if x > 0 and y + 1 < side { [c - 1] } else { [] }
    above = if x + 1 < side and y > 0 { [c - side] } else { [] }
    corner = if x > 0 and y > 0 { [c - side - 1] } else { [] }
    List.concat(List.concat(here, left), List.concat(above, corner))
}

block_all : U64, (U64 -> Bool) -> Bool
block_all = |b, ok| ok(b) and ok(b + 1) and ok(b + side) and ok(b + side + 1)

owner_of : List(U8), U64 -> U8
owner_of = |owner, c| List.get(owner, c) ?? 0

## Cells of the growing layout that sit in a 2x2 block of sea.
pool_cells : List(U8) -> List(U64)
pool_cells = |owner| {
    sea = |k| owner_of(owner, k) == sea_owner
    List.keep_if(all_cells, |c| List.any(blocks_of(c), |b| block_all(b, sea)))
}

sea_connected : List(U8) -> Bool
sea_connected = |owner| {
    sea = List.keep_if(all_cells, |c| owner_of(owner, c) == sea_owner)
    match List.first(sea) {
        Ok(start) => List.len(component(start, |k| owner_of(owner, k) == sea_owner)) == List.len(sea)
        Err(_) => Bool.False
    }
}

## The distinct islands next to a cell, in neighbour order.
adjacent_islands : List(U8), U64 -> List(U8)
adjacent_islands = |owner, c| List.fold(neighbours(c), [], |found, n| {
    o = owner_of(owner, n)
    if o != sea_owner and !List.contains(found, o) { List.append(found, o) } else { found }
})

## Turns a sea cell into land: a new island when it touches none, part of the
## one island it touches otherwise, never when it would join two islands, grow
## one past the largest size or cut the sea in two.
try_land : Grow, U64 -> { ok : Bool, grow : Grow }
try_land = |state, c| {
    adj = adjacent_islands(state.owner, c)
    joined = List.first(adj) ?? sea_owner
    joined_size = List.get(state.sizes, joined.to_u64()) ?? 0
    blocked = owner_of(state.owner, c) != sea_owner or List.len(adj) >= 2 or (List.len(adj) == 1 and joined_size >= max_island)
    if blocked {
        { ok: Bool.False, grow: state }
    } else {
        id = if List.len(adj) == 1 { joined } else { List.len(state.sizes).to_u8_wrap() }
        owner = RocList.replace_at(state.owner, c, id)
        if sea_connected(owner) {
            sizes = if List.len(adj) == 1 { RocList.replace_at(state.sizes, joined.to_u64(), joined_size + 1) } else { List.append(state.sizes, 1) }
            { ok: Bool.True, grow: { owner: owner, sizes: sizes } }
        } else {
            { ok: Bool.False, grow: state }
        }
    }
}

fresh_grow : Grow
fresh_grow = { owner: List.repeat(sea_owner, cell_count), sizes: [] }

generate : U64 -> { owner : List(U8), clues : List(U8) }
generate = |puzzle| generate_depth(puzzle, 0)

generate_depth : U64, U64 -> { owner : List(U8), clues : List(U8) }
generate_depth = |puzzle, depth| {
    outcome = attempts(U64.bitwise_xor(puzzle, 11400714819323198485), 0)
    if outcome.done or depth >= 3 {
        finish(outcome.grow)
    } else {
        generate_depth(Rng.step(puzzle), depth + 1)
    }
}

## Up to sixteen tries, each seeding islands and then breaking the pools.
attempts : U64, U64 -> { done : Bool, grow : Grow, r : U64 }
attempts = |r, k| {
    seeded = seed_islands(r)
    broken = break_pools(seeded.grow, seeded.r, 0)
    if broken.done or k + 1 >= 16 { broken } else { attempts(broken.r, k + 1) }
}

## Six tries at a new island, each grown toward two to five cells.
seed_islands : U64 -> { grow : Grow, r : U64 }
seed_islands = |start_r| List.fold(List.repeat(0, 6), { grow: fresh_grow, r: start_r }, |acc, _k| {
    r1 = Rng.step(acc.r)
    start = r1 % cell_count
    if owner_of(acc.grow.owner, start) != sea_owner or !list_empty(adjacent_islands(acc.grow.owner, start)) {
        { grow: acc.grow, r: r1 }
    } else {
        placed = try_land(acc.grow, start)
        if !placed.ok {
            { grow: acc.grow, r: r1 }
        } else {
            id = (List.len(placed.grow.sizes) - 1).to_u8_wrap()
            r2 = Rng.step(r1)
            target = 2 + r2 % 4
            List.fold(List.repeat(0, 12), { grow: placed.grow, r: r2 }, |g, _step| {
                size = List.get(g.grow.sizes, id.to_u64()) ?? 0
                candidates = List.fold(all_cells, [], |found, c|
                    if owner_of(g.grow.owner, c) == id {
                        List.fold(neighbours(c), found, |f, n| if owner_of(g.grow.owner, n) == sea_owner and !List.contains(f, n) { List.append(f, n) } else { f })
                    } else {
                        found
                    })
                if size >= target or list_empty(candidates) {
                    g
                } else {
                    r3 = Rng.step(g.r)
                    pick = List.get(candidates, r3 % List.len(candidates)) ?? 0
                    tried = try_land(g.grow, pick)
                    { grow: tried.grow, r: r3 }
                }
            })
        }
    }
})

## Lands one pool cell at a time, preferring cells that extend a small island,
## until no 2x2 block of sea is left or 200 picks have been made.
break_pools : Grow, U64, U64 -> { done : Bool, grow : Grow, r : U64 }
break_pools = |state, r, tries| {
    pooled = pool_cells(state.owner)
    if list_empty(pooled) {
        { done: Bool.True, grow: state, r: r }
    } else if tries >= 200 {
        { done: Bool.False, grow: state, r: r }
    } else {
        extend = List.keep_if(pooled, |c| {
            adj = adjacent_islands(state.owner, c)
            small = (List.get(state.sizes, (List.first(adj) ?? 0).to_u64()) ?? 0) < 4
            List.len(adj) == 1 and small
        })
        choices = if list_empty(extend) { pooled } else { extend }
        r1 = Rng.step(r)
        pick = List.get(choices, r1 % List.len(choices)) ?? 0
        tried = try_land(state, pick)
        break_pools(tried.grow, r1, tries + 1)
    }
}

## Each island's size goes on its lowest-numbered cell.
finish : Grow -> { owner : List(U8), clues : List(U8) }
finish = |state| {
    clues = List.map_with_index(state.owner, |o, c| {
        first = List.fold(all_cells, no_cell, |found, k| if found == no_cell and owner_of(state.owner, k) == o { k } else { found })
        if o != sea_owner and first == c { (List.get(state.sizes, o.to_u64()) ?? 0).to_u8_wrap() } else { 0 }
    })
    { owner: state.owner, clues: clues }
}

# --- the player's grid -------------------------------------------------------------

mark_at : Model, U64 -> U8
mark_at = |model, c| List.get(model.marks, c) ?? 0

clue_at : Model, U64 -> U8
clue_at = |model, c| List.get(model.clues, c) ?? 0

is_sea : Model, U64 -> Bool
is_sea = |model, c| mark_at(model, c) == 1

sea_count : Model -> U64
sea_count = |model| List.count_if(model.marks, |m| m == 1)

sea_parts : Model -> U64
sea_parts = |model| {
    out = List.fold(all_cells, { seen: [], parts: 0 }, |acc, c|
        if is_sea(model, c) and !List.contains(acc.seen, c) {
            { seen: List.concat(acc.seen, component(c, |k| is_sea(model, k))), parts: acc.parts + 1 }
        } else {
            acc
        })
    out.parts
}

pools : Model -> U64
pools = |model| List.count_if(all_cells, |b| b % side + 1 < side and b / side + 1 < side and block_all(b, |k| is_sea(model, k)))

clue_cells : Model -> List(U64)
clue_cells = |model| List.keep_if(all_cells, |c| clue_at(model, c) > 0)

## The cells joined to a numbered cell through numbers and island marks.
island_size : Model, U64 -> U64
island_size = |model, c| List.len(component(c, |k| clue_at(model, k) > 0 or mark_at(model, k) == 2))

solved : Model -> Bool
solved = |model| {
    if sea_count(model) == 0 or sea_parts(model) != 1 or pools(model) != 0 {
        Bool.False
    } else {
        checked = List.fold(all_cells, { seen: [], ok: Bool.True }, |acc, c|
            if !acc.ok or is_sea(model, c) or List.contains(acc.seen, c) {
                acc
            } else {
                region = component(c, |k| !is_sea(model, k))
                numbered = List.keep_if(region, |k| clue_at(model, k) > 0)
                size_ok = (List.first(numbered) ?? no_cell) != no_cell and clue_at(model, List.first(numbered) ?? 0).to_u64() == List.len(region)
                { seen: List.concat(acc.seen, region), ok: List.len(numbered) == 1 and size_ok }
            })
        checked.ok
    }
}

## Live arcade score: correct sea and completed islands pay, wrong
## sea, pools and split sea cost. Derived, so replay needs no field.
islands_complete : Model -> U64
islands_complete = |model| List.count_if(clue_cells(model), |c| List.len(component(c, |k| !is_sea(model, k))) == clue_at(model, c).to_u64())

overfilled : Model -> Bool
overfilled = |model| List.any(clue_cells(model), |c| island_size(model, c) > clue_at(model, c).to_u64())

score : Model -> U64
score = |model| {
    correct = List.count_if(all_cells, |c| is_sea(model, c) and owner_of(model.owner, c) == sea_owner)
    wrong = sea_count(model) - correct
    earned = correct * 10 + islands_complete(model) * 50 + (if model.won { 200 } else { 0 })
    owed = wrong * 15 + pools(model) * 20 + (if sea_parts(model) > 1 { (sea_parts(model) - 1) * 10 } else { 0 })
    if earned > owed { earned - owed } else { 0 }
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
    Mark(cell, mark) => set_mark(model, cell, mark)
    Cycle(cell) => set_mark(model, cell, (mark_at(model, cell) + 1) % 3)
    Hint => {
        target = List.fold(all_cells, no_cell, |found, c| {
            if found == no_cell and owner_of(model.owner, c) == sea_owner and mark_at(model, c) != 1 { c } else { found }
        })
        if target == no_cell { model } else { set_mark(model, target, 1) }
    }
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

## Marks a cell as unknown (0), sea (1) or island (2), unless the puzzle is
## solved, the cell is numbered or it already holds that mark.
set_mark : Model, U64, U8 -> Model
set_mark = |model, cell, mark| {
    old = mark_at(model, cell)
    if model.won or clue_at(model, cell) > 0 or old == mark {
        model
    } else {
        marked = { ..model, marks: RocList.replace_at(model.marks, cell, mark), undo: List.append(model.undo, { cell: cell, mark: old }), moves: model.moves + 1 }
        if solved(marked) {
            { ..marked, won: Bool.True, message: "Solved in ${marked.moves.to_str()} moves." }
        } else if pools(marked) > 0 {
            { ..marked, message: "Pool! A 2x2 block of sea at ${cell_name(cell)}." }
        } else if overfilled(marked) {
            { ..marked, message: "An island is overfull after ${cell_name(cell)}." }
        } else if mark == 1 {
            { ..marked, message: "${cell_name(cell)} is sea." }
        } else if mark == 2 {
            { ..marked, message: "${cell_name(cell)} is marked as island." }
        } else {
            { ..marked, message: "Cleared ${cell_name(cell)}." }
        }
    }
}

mark_word : U8 -> Str
mark_word = |mark| if mark == 1 { "sea" } else if mark == 2 { "dot" } else { "clear" }

canonical : Model, Command -> Str
canonical = |next, command| match command {
    Reset => "reset"
    NewPuzzle => "new"
    Mark(cell, _mark) => "${mark_word(mark_at(next, cell))} ${cell_name(cell)}"
    Cycle(cell) => "${mark_word(mark_at(next, cell))} ${cell_name(cell)}"
    UndoLast => "undo"
    Hint => match List.last(next.undo) {
        Ok(entry) => "sea ${cell_name(entry.cell)}"
        Err(_) => ""
    }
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

## clear, sea or dot as 0, 1 or 2, and 3 for any other word.
mark_code : Str -> U8
mark_code = |word| if word == "clear" { 0 } else if word == "sea" { 1 } else if word == "dot" { 2 } else { 3 }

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
        } else if text == "hint" or text == "h" {
            Hint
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
        if valid and (y == 8 or y == 13) {
            ## Button row under the grid: [Undo] [Hint] [New] [Reset].
            if x < 7 { UndoLast }
            else if x < 14 { Hint }
            else if x < 20 { NewPuzzle }
            else if x < 27 { Reset }
            else { Invalid }
        } else if valid and x >= 4 and y >= 1 and (x - 4) / 2 < side and y - 1 < side {
            Cycle((y - 1) * side + (x - 4) / 2)
        } else {
            Invalid
        }
    }
    Err(_) => Invalid
}

# --- views and records ---------------------------------------------------------------

cell_char : Model, U64 -> Str
cell_char = |model, c| {
    clue = clue_at(model, c)
    mark = mark_at(model, c)
    if clue > 0 { clue.to_str() } else if mark == 1 { "#" } else if mark == 2 { "*" } else { "." }
}

grid_lines : Model -> List(Str)
grid_lines = |model| {
    columns = List.map_with_index(List.repeat(0, side), |_zero, i| i)
    header = "   ${Str.join_with(List.map(columns, |col| " ${(col + 1).to_str()}"), "")}"
    rows = List.map(columns, |row| {
        letter = bytes_to_str([(row + 65).to_u8_wrap()], "?")
        "${letter}  ${Str.join_with(List.map(columns, |col| " ${cell_char(model, row * side + col)}"), "")}"
    })
    List.concat([header], rows)
}

island_texts : Model -> List(Str)
island_texts = |model| List.map(clue_cells(model), |c| "${cell_name(c)} ${island_size(model, c).to_str()}/${clue_at(model, c).to_str()}${if island_size(model, c) > clue_at(model, c).to_u64() { "!" } else { "" }}")

view : Model -> Str
view = |model| {
    state = if model.won { "solved" } else { "solving" }
    title = "NURIKABE 7x7  seed=${model.seed.to_str()}  puzzle ${model.puzzle.to_str()}  ${state}"
    islands = "Islands: ${Str.join_with(island_texts(model), ", ")}"
    status = "Sea ${sea_count(model).to_str()} · Sea parts ${sea_parts(model).to_str()} · Pools ${pools(model).to_str()} · Moves ${model.moves.to_str()} · Score ${score(model).to_str()} · Islands ${islands_complete(model).to_str()}/${List.len(clue_cells(model)).to_str()}"
    "${title}\n${Str.join_with(grid_lines(model), "\n")}\n${islands}\n${status}\n${model.message}\n${help_line}"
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
    List.fold(words, Rng.step(U64.bitwise_xor(model.puzzle, 6364136223846793005)), |h, w| Rng.step(U64.bitwise_xor(h, w.to_u64())))
}

## Public records hold the numbers and the player's marks, never the layout.
records : Model -> Str
records = |model| {
    outcome = if model.won { "won" } else { "in_progress" }
    cells = Str.join_with(List.map(all_cells, |c| cell_char(model, c)), "")
    RocJson.encode_or(RocJson.Object([
        { key: "app_id", value: RocJson.String("nurikabe") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "puzzle", value: RocJson.String(model.puzzle.to_str()) },
        { key: "clues", value: RocJson.Array(List.map(clue_cells(model), |c| RocJson.String("${cell_name(c)} ${clue_at(model, c).to_str()}"))) },
        { key: "cells", value: RocJson.String(cells) },
        { key: "islands", value: RocJson.from_strings(island_texts(model)) },
        { key: "sea", value: RocJson.Number(sea_count(model).to_str()) },
        { key: "sea_parts", value: RocJson.Number(sea_parts(model).to_str()) },
        { key: "pools", value: RocJson.Number(pools(model).to_str()) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "board", value: RocJson.String(Str.join_with(grid_lines(model), "\n")) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "history_length", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("nurikabe") },
            { key: "result_kind", value: RocJson.String("puzzle") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome) },
            { key: "score", value: RocJson.Number(score(model).to_str()) },
            { key: "summary", value: RocJson.String("${sea_count(model).to_str()} sea cells, ${model.moves.to_str()} moves") },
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

## Every sea cell of the hidden layout painted in reading order.
solve_commands : Model -> List(Str)
solve_commands = |model| List.map(List.keep_if(all_cells, |c| owner_of(model.owner, c) == sea_owner), |c| "sea ${cell_name(c)}")

layout_text : Model -> Str
layout_text = |model| Str.join_with(List.map(model.owner, |o| if o == sea_owner { "#" } else { "." }), "")

clue_texts : Model -> List(Str)
clue_texts = |model| List.map(clue_cells(model), |c| "${cell_name(c)} ${clue_at(model, c).to_str()}")

## List.set reports an index out of range; every index here is in range.

expect clue_texts(init(0)) == ["A4 5", "B2 4", "C5 2", "D7 4", "E2 7"]
expect layout_text(init(0)) == "###....#..###.#..#.######.#.#...##.#...#..#.#####"
expect clue_texts(init(7)) == ["A1 3", "A5 5", "C2 4", "E4 4", "F2 4", "G7 1"]
expect layout_text(init(7)) == "...#.######..##..#..##..#######...##..#.###..###."

# Every seeded layout solves: painting its sea wins.
expect List.all(List.map_with_index(List.repeat(0, 12), |_zero, i| i * 7919), |seed| {
    m = init(seed)
    play(seed, solve_commands(m)).won
})

expect hash(init(0)) == 2704935493458550918

expect {
    m = play(0, solve_commands(init(0)))
    m.won and m.moves == 27 and m.message == "Solved in 27 moves." and hash(m) == 6186193437530171382 and List.len(m.history) == 27 and update(m, 0, "dot a1") == m and update(m, 0, "undo") == m
}

expect {
    click = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":6,\"y\":3}"
    m = play(0, ["b3", "b3", "sea a1", "dot a2", "undo", "clear a1", click])
    m.history == ["sea B3", "dot B3", "sea A1", "dot A2", "undo", "clear A1", "sea C2"] and m.message == "C2 is sea." and hash(m) == 12050084352554397665
}

expect {
    m = play(0, ["sea f6", "sea f7", "sea g6", "sea g7", "sea a1"])
    pools(m) == 1 and sea_parts(m) == 2 and sea_count(m) == 5 and hash(m) == 1202160295396248549 and !m.won
}

expect {
    m = play(0, ["dot a5", "dot a6"])
    island_texts(m) == ["A4 3/5", "B2 1/4", "C5 1/2", "D7 1/4", "E2 1/7"] and m.message == "A6 is marked as island."
}

expect {
    m = play(0, ["new"])
    m.puzzle == 8748534153485358512 and clue_texts(m) == ["A2 6", "A4 4", "C7 4", "E1 4", "E4 5"] and layout_text(m) == "#.#....#.######....#.######...#..#...##.#.###..##" and hash(m) == 18020022201095432539 and m.history == ["new"] and update(m, 0, "reset") == init(0)
}

expect {
    rows = grid_lines(play(0, ["sea b3"]))
    rows == ["    1 2 3 4 5 6 7", "A   . . . 5 . . .", "B   . 4 # . . . .", "C   . . . . 2 . .", "D   . . . . . . 4", "E   . 7 . . . . .", "F   . . . . . . .", "G   . . . . . . ."]
}

# Snapshots replay to the same grid and refuse tampering.
expect {
    m = play(3, ["sea a1", "b2", "b2", "undo", "new", "d4", "dot e5"])
    text = snapshot(m)
    forged = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("3") },
        { key: "history", value: RocJson.from_strings(m.history) },
        { key: "hash", value: RocJson.String("1") },
    ]), "{}")
    m.history == ["sea B2", "dot B2", "undo", "new", "sea D4", "dot E5"] and hash(m) == 2933067739660022559 and restore(text) == m and restore(forged) == init(0) and restore("{}") == init(0)
}

# Rejected commands leave the model exactly as it was.
expect {
    m = init(0)
    List.all(["", "h1", "a8", "a4", "sea a4", "clear a1", "sea", "paint a1", "sea a1 b1", "undo", "reset", "fly", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":3,\"y\":1}"], |bad| update(m, 0, bad) == m)
}

expect {
    m = update(init(0), 0, "hint")
    m.history == ["sea A1"] and score(m) == 10 and restore(snapshot(m)) == m
}
expect {
    click = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":8,\"y\":8}"
    update(init(0), 0, click).history == ["sea A1"] and Str.contains(view(init(0)), "[Hint]")
}
expect {
    m = play(0, solve_commands(init(0)))
    m.won and score(m) > 200 and islands_complete(m) == List.len(clue_cells(m))
}
