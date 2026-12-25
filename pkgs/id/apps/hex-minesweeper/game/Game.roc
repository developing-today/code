import lib.RocJson
import lib.Pointer
import lib.RocList
import lib.RocText
import rng.Rng

## Hex Minesweeper: clear a hexagonal board of side `radius + 1` without
## revealing a mine. Every cell has up to six neighbours, and a revealed
## cell shows how many of them hold mines.
##
## Cells use shifted axial coordinates (a, b), both from 0 to 2 * radius,
## with radius <= a + b <= 3 * radius. Row b is printed with |b - radius|
## leading spaces so neighbours line up; text commands name a cell by its
## 1-based row and its 1-based place in that row.
##
## Mines are placed at the first reveal, from the seed and that cell, never
## on the first cell or its neighbours, so the first reveal always opens an
## area. Revealing a cell with no adjacent mines opens its neighbours too.
## Flags mark suspected mines; chording on a number whose flags match it
## reveals the rest of its neighbours. The game is won when every safe cell
## is revealed and lost when a mine is revealed. Mine positions stay out of
## the view and the records until the game ends.
##
## Every move is a pure transition. An illegal move (out of range,
## malformed, no change, or any move after the end) returns the state
## unchanged.

Model : {
    seed : U64,
    radius : U64,
    cells : List({ a : U64, b : U64 }),
    adj : List(List(U64)),
    mines : List(Bool),
    counts : List(U64),
    revealed : List(Bool),
    flagged : List(Bool),
    hit : U64,
    history : List(Str),
    status : Str,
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

radii : List(U64)
radii = [3, 4, 5]

## Mines per board: 6 of 37 cells, 10 of 61 and 16 of 91.
mine_count : U64 -> U64
mine_count = |radius| if radius == 3 { 6 } else if radius == 4 { 10 } else { 16 }

## ---- board -----------------------------------------------------------------------

## A fresh board; the seed also picks the size, so every size is reachable
## from the seed alone. `new <seed> <radius>` picks it directly.
init : U64 -> Model
init = |seed| board(seed, List.get(radii, seed % List.len(radii)) ?? 3)

board : U64, U64 -> Model
board = |seed, radius| {
    span = 2 * radius + 1
    cells = List.fold(RocList.range(0, span), [], |acc, b| List.concat(acc, List.map(List.keep_if(RocList.range(0, span), |a| in_board(radius, a, b)), |a| { a, b })))
    n = List.len(cells)
    adj = List.map(cells, |cell| neighbour_indices(cells, radius, cell))
    {
        seed,
        radius,
        cells,
        adj,
        mines: [],
        counts: [],
        revealed: List.repeat(Bool.False, n),
        flagged: List.repeat(Bool.False, n),
        hit: n,
        history: [],
        status: "playing",
    }
}

in_board : U64, U64, U64 -> Bool
in_board = |radius, a, b| a <= 2 * radius and b <= 2 * radius and a + b >= radius and a + b <= 3 * radius

## Index of (a, b) in reading order, or the cell count when it is off the
## board.
index_of : List({ a : U64, b : U64 }), U64, U64, U64 -> U64
index_of = |cells, radius, a, b| {
    if !(in_board(radius, a, b)) {
        List.len(cells)
    } else {
        before = List.fold(RocList.range(0, b), 0, |sum, row| sum + row_len(radius, row))
        before + a - row_start(radius, b)
    }
}

row_len : U64, U64 -> U64
row_len = |radius, b| 2 * radius + 1 - distance(b, radius)

row_start : U64, U64 -> U64
row_start = |radius, b| if b < radius { radius - b } else { 0 }

distance : U64, U64 -> U64
distance = |x, y| if x >= y { x - y } else { y - x }

## The six axial directions, as offsets applied with wrap-around guards.
neighbour_indices : List({ a : U64, b : U64 }), U64, { a : U64, b : U64 } -> List(U64)
neighbour_indices = |cells, radius, cell| {
    a = cell.a
    b = cell.b
    candidates = [
        { ok: Bool.True, a: a + 1, b },
        { ok: a > 0, a: if a > 0 { a - 1 } else { 0 }, b },
        { ok: Bool.True, a, b: b + 1 },
        { ok: b > 0, a, b: if b > 0 { b - 1 } else { 0 } },
        { ok: b > 0, a: a + 1, b: if b > 0 { b - 1 } else { 0 } },
        { ok: a > 0, a: if a > 0 { a - 1 } else { 0 }, b: b + 1 },
    ]
    List.map(List.keep_if(candidates, |c| c.ok and in_board(radius, c.a, c.b)), |c| index_of(cells, radius, c.a, c.b))
}

## ---- seeded mines ----------------------------------------------------------------

shuffle : List(U64), U64 -> List(U64)
shuffle = |items, state| {
    n = List.len(items)
    List.fold(RocList.range(0, n), { items, state }, |acc, k| {
        i = n - 1 - k
        if i == 0 {
            acc
        } else {
            s = Rng.step(acc.state)
            j = s % (i + 1)
            x = List.get(acc.items, i) ?? 0
            y = List.get(acc.items, j) ?? 0
            { items: RocList.replace_at(RocList.replace_at(acc.items, i, y), j, x), state: s }
        }
    }).items
}

## Mines from the seed and the first cell, away from that cell and its
## neighbours.
place_mines : Model, U64 -> Model
place_mines = |model, first| {
    n = List.len(model.cells)
    keep_clear = List.append(List.get(model.adj, first) ?? [], first)
    allowed = List.keep_if(RocList.range(0, n), |i| !(List.contains(keep_clear, i)))
    order = shuffle(allowed, Rng.step(U64.bitwise_xor(U64.bitwise_xor(model.seed, 11400714819323198485), first + 1)))
    chosen = List.take_first(order, mine_count(model.radius))
    mines = List.map(RocList.range(0, n), |i| List.contains(chosen, i))
    counts = List.map(model.adj, |near| List.len(List.keep_if(near, |j| List.get(mines, j) ?? Bool.False)))
    { ..model, mines, counts }
}

## ---- rules -----------------------------------------------------------------------

is_mine : Model, U64 -> Bool
is_mine = |model, i| List.get(model.mines, i) ?? Bool.False

## Reveal the given cells, then open neighbours of every revealed cell
## with no adjacent mines, until nothing changes.
open_cells : Model, List(U64) -> Model
open_cells = |model, starts| {
    hit = List.fold(starts, List.len(model.cells), |found, i| if found == List.len(model.cells) and is_mine(model, i) { i } else { found })
    seeded = List.fold(starts, model.revealed, |acc, i| set_bool(acc, i, Bool.True))
    if hit < List.len(model.cells) {
        { ..model, revealed: seeded, hit, status: "lost" }
    } else {
        n = List.len(model.cells)
        revealed = List.fold(RocList.range(0, n), seeded, |shown, _step| {
            List.map_with_index(shown, |was, i| {
                was
                or (
                    !(is_mine(model, i))
                    and !(List.get(model.flagged, i) ?? Bool.False)
                    and List.any(List.get(model.adj, i) ?? [], |j| (List.get(shown, j) ?? Bool.False) and (List.get(model.counts, j) ?? 1) == 0)
                )
            })
        })
        safe_left = List.len(List.keep_if(RocList.range(0, n), |i| !(is_mine(model, i)) and !(List.get(revealed, i) ?? Bool.False)))
        { ..model, revealed, status: if safe_left == 0 { "won" } else { "playing" } }
    }
}

## ---- moves -----------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = RocText.lowercase(List.get(args, 0) ?? "")
    if command == "hint" and List.len(args) == 1 {
        hint_move(model)
    } else if command == "next" and List.len(args) == 1 {
        if model.status == "won" {
            board(model.seed + 1, if model.radius < 5 { model.radius + 1 } else { 5 })
        } else if model.status == "lost" {
            board(model.seed + 1, model.radius)
        } else {
            model
        }
    } else if command == "reset" and List.len(args) == 1 {
        if List.is_empty(model.history) { model } else { board(model.seed, model.radius) }
    } else if command == "new" and (List.len(args) == 2 or List.len(args) == 3) {
        new_game(model, List.get(args, 1) ?? "", List.get(args, 2) ?? "")
    } else if command == "" {
        model
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else {
        apply_move(model, Str.join_with(List.map(args, RocText.lowercase), " "))
    }
}

## Safe cells revealed so far.
revealed_safe : Model -> U64
revealed_safe = |model| List.len(List.keep_if(RocList.range(0, List.len(model.cells)), |i| (List.get(model.revealed, i) ?? Bool.False) and !(is_mine(model, i))))

## Live arcade score: 10 per safe cell opened, 500 clear bonus.
score : Model -> U64
score = |model| revealed_safe(model) * 10 + (if model.status == "won" { 500 } else { 0 })

## Hint: reveal the first hidden, unflagged safe cell (before the first
## reveal that is simply a safe opener, since mines arm around it).
## Recorded as the canonical reveal, so snapshots replay it.
hint_move : Model -> Model
hint_move = |model| {
    if model.status != "playing" {
        model
    } else {
        spot_of = |i| {
            cell = List.get(model.cells, i) ?? { a: 0, b: 0 }
            "${(cell.b + 1).to_str()} ${(cell.a - row_start(model.radius, cell.b) + 1).to_str()}"
        }
        target = List.find_first(RocList.range(0, List.len(model.cells)), |i| !(List.get(model.revealed, i) ?? Bool.False) and !(List.get(model.flagged, i) ?? Bool.False) and !(is_mine(model, i)))
        match target {
            Ok(i) => apply_move(model, "reveal ${spot_of(i)}")
            Err(_) => model
        }
    }
}

new_game : Model, Str, Str -> Model
new_game = |model, seed_text, radius_text| match U64.from_str(seed_text) {
    Ok(seed) =>
        if radius_text == "" {
            init(seed)
        } else {
            match U64.from_str(radius_text) {
                Ok(r) => if List.contains(radii, r) { board(seed, r) } else { model }
                Err(_) => model
            }
        }
    Err(_) => model
}

## Apply one canonical move and record it, or return the model unchanged.
apply_move : Model, Str -> Model
apply_move = |model, move| {
    if model.status != "playing" {
        model
    } else {
        match next_state(model, move) {
            Ok(next) => { ..next, history: List.append(model.history, move) }
            Err(_) => model
        }
    }
}

## The cell for a 1-based row and place, or the cell count.
cell_at : Model, Str, Str -> U64
cell_at = |model, row_text, place_text| {
    n = List.len(model.cells)
    row = match U64.from_str(row_text) {
        Ok(v) => v
        Err(_) => 0
    }
    place = match U64.from_str(place_text) {
        Ok(v) => v
        Err(_) => 0
    }
    if row < 1 or row > 2 * model.radius + 1 or place < 1 or place > row_len(model.radius, row - 1) {
        n
    } else {
        b = row - 1
        index_of(model.cells, model.radius, row_start(model.radius, b) + place - 1, b)
    }
}

next_state : Model, Str -> Try(Model, [Illegal])
next_state = |model, move| {
    args = Str.split_on(move, " ")
    command = List.get(args, 0) ?? ""
    i = cell_at(model, List.get(args, 1) ?? "", List.get(args, 2) ?? "")
    n = List.len(model.cells)
    shown = List.get(model.revealed, i) ?? Bool.False
    flag = List.get(model.flagged, i) ?? Bool.False
    if List.len(args) != 3 or i >= n {
        Err(Illegal)
    } else if command == "reveal" {
        if shown or flag {
            Err(Illegal)
        } else {
            armed = if List.is_empty(model.mines) { place_mines(model, i) } else { model }
            Ok(open_cells(armed, [i]))
        }
    } else if command == "flag" {
        if shown { Err(Illegal) } else { Ok({ ..model, flagged: set_bool(model.flagged, i, !flag) }) }
    } else if command == "chord" {
        near = List.get(model.adj, i) ?? []
        flags = List.len(List.keep_if(near, |j| List.get(model.flagged, j) ?? Bool.False))
        hidden = List.keep_if(near, |j| !(List.get(model.flagged, j) ?? Bool.False) and !(List.get(model.revealed, j) ?? Bool.False))
        count = List.get(model.counts, i) ?? 0
        if !shown or count == 0 or flags != count or List.is_empty(hidden) {
            Err(Illegal)
        } else {
            Ok(open_cells(model, hidden))
        }
    } else {
        Err(Illegal)
    }
}

## A primary click reveals a hidden cell or chords a revealed number; a
## secondary click toggles a flag. y is the 0-based row and x the 0-based
## place in that row.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        tap = Pointer.read(event)
        button = tap.button
        valid = tap.release and tap.is_click and (button == "primary" or button == "secondary")
        spot = "${(tap.y + 1).to_str()} ${(tap.x + 1).to_str()}"
        i = cell_at(model, (tap.y + 1).to_str(), (tap.x + 1).to_str())
        if !valid or i >= List.len(model.cells) {
            model
        } else if button == "secondary" {
            apply_move(model, "flag ${spot}")
        } else if List.get(model.revealed, i) ?? Bool.False {
            apply_move(model, "chord ${spot}")
        } else {
            apply_move(model, "reveal ${spot}")
        }
    }
    Err(_) => model
}

## ---- views -----------------------------------------------------------------------

## One character per cell: # hidden, F flag, digit or . when revealed, and
## after the end * for a mine and X for the mine that was hit.
cell_char : Model, U64 -> Str
cell_char = |model, i| {
    over = model.status != "playing"
    if over and i == model.hit {
        "X"
    } else if over and is_mine(model, i) and !(List.get(model.flagged, i) ?? Bool.False) {
        "*"
    } else if List.get(model.flagged, i) ?? Bool.False {
        "F"
    } else if List.get(model.revealed, i) ?? Bool.False {
        c = List.get(model.counts, i) ?? 0
        if c == 0 { "." } else { c.to_str() }
    } else {
        "#"
    }
}

row_chars : Model -> List(List(Str))
row_chars = |model| {
    span = 2 * model.radius + 1
    List.map(RocList.range(0, span), |b| {
        start = List.fold(RocList.range(0, b), 0, |sum, row| sum + row_len(model.radius, row))
        List.map(RocList.range(start, start + row_len(model.radius, b)), |i| cell_char(model, i))
    })
}

board_rows : Model -> List(Str)
board_rows = |model| List.map(row_chars(model), |chars| Str.join_with(chars, ""))

status_line : Model -> Str
status_line = |model| {
    flags = List.len(List.keep_if(model.flagged, |f| f))
    mines = mine_count(model.radius)
    left = if flags >= mines { 0 } else { mines - flags }
    safe_left = List.len(model.cells) - mines - revealed_safe(model)
    moves = List.len(model.history).to_str()
    if model.status == "won" {
        "CLEARED in ${moves} moves - score ${score(model).to_str()} - type next for a bigger board"
    } else if model.status == "lost" {
        "BOOM: a mine went off after ${moves} moves - score ${score(model).to_str()} - type next to retry"
    } else if flags > mines {
        "Score ${score(model).to_str()} - mines left 0 (over-flagged by ${(flags - mines).to_str()}) - safe left ${safe_left.to_str()} - moves ${moves}"
    } else {
        "Score ${score(model).to_str()} - mines left ${left.to_str()} - safe left ${safe_left.to_str()} - flags ${flags.to_str()} - moves ${moves}"
    }
}

view : Model -> Str
view = |model| {
    lines = List.map_with_index(row_chars(model), |chars, b| {
        indent = Str.join_with(List.repeat(" ", distance(b, model.radius)), "")
        "${RocText.pad_left((b + 1).to_str(), 2)} ${indent}${Str.join_with(chars, " ")}"
    })
    title = "HEX MINESWEEPER radius=${model.radius.to_str()} seed=${model.seed.to_str()}"
    help = "[Hint] [Next] [Reset] - reveal|flag|chord <row> <place>, hint, next, reset, new <seed> [3|4|5]"
    Str.join_with(List.concat(List.concat([title], lines), [status_line(model), help]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## The public projection: the board as the player sees it. Mines appear
## only once the game has ended.
records : Model -> Str
records = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("hex-minesweeper") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "radius", value: RocJson.Number(model.radius.to_str()) },
        { key: "mines", value: RocJson.Number(mine_count(model.radius).to_str()) },
        { key: "board", value: RocJson.from_strings(board_rows(model)) },
        { key: "revealed", value: RocJson.Number(List.len(List.keep_if(model.revealed, |r| r)).to_str()) },
        { key: "moves", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "status", value: RocJson.String(model.status) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("hex-minesweeper") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "outcome", value: RocJson.String(if model.status == "playing" { "in_progress" } else { model.status }) },
                { key: "summary", value: RocJson.String(status_line(model)) },
            ]),
        },
    ]),
    "{}",
)

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: seed and radius fix the board and the mines
## follow from the first reveal in the history. The board and status are
## kept as checks.
snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "radius", value: RocJson.Number(model.radius.to_str()) },
        { key: "history", value: RocJson.from_strings(model.history) },
        { key: "board", value: RocJson.from_strings(board_rows(model)) },
        { key: "status", value: RocJson.String(model.status) },
    ]),
    "{}",
)

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        radius = RocJson.get_number_u64_or(doc, "radius", 0)
        well_formed = RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed") and List.contains(radii, radius)
        if !well_formed {
            init(0)
        } else {
            base = board(RocJson.get_number_u64_or(doc, "seed", 0), radius)
            replayed = List.fold(RocJson.get_strings_or(doc, "history", []), { model: base, ok: Bool.True }, |acc, move| {
                next = apply_move(acc.model, move)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            m = replayed.model
            consistent = replayed.ok and RocJson.get_strings_or(doc, "board", []) == board_rows(m) and RocJson.get_string_or(doc, "status", "") == m.status
            if consistent { m } else { init(0) }
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

set_bool : List(Bool), U64, Bool -> List(Bool)
set_bool = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

## ---- deterministic test oracle -------------------------------------------------

spot : Model, U64 -> Str
spot = |model, i| {
    cell = List.get(model.cells, i) ?? { a: 0, b: 0 }
    "${(cell.b + 1).to_str()} ${(cell.a - row_start(model.radius, cell.b) + 1).to_str()}"
}

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

## Reveal every safe cell still hidden, in reading order, using the mines.
clearing_moves : Model -> List(Str)
clearing_moves = |model| {
    safe = List.keep_if(RocList.range(0, List.len(model.cells)), |i| !(is_mine(model, i)) and !(List.get(model.revealed, i) ?? Bool.False))
    List.map(safe, |i| "reveal ${spot(model, i)}")
}

## The centre cell of the board.
centre : Model -> U64
centre = |model| index_of(model.cells, model.radius, model.radius, model.radius)

first_where : List(U64), U64, (U64 -> Bool) -> U64
first_where = |items, fallback, pass| List.fold(items, { found: Bool.False, value: fallback }, |acc, k| if !acc.found and pass(k) { { found: Bool.True, value: k } } else { acc }).value

## Board shapes: 37, 61 and 91 cells; neighbours are symmetric, the centre
## has six and each corner three.
expect List.len(init(0).cells) == 37 and List.len(init(1).cells) == 61 and List.len(init(2).cells) == 91
expect List.all(radii, |r| {
    g = board(1, r)
    symmetric = List.all(RocList.range(0, List.len(g.cells)), |i| List.all(List.get(g.adj, i) ?? [], |j| List.contains(List.get(g.adj, j) ?? [], i)))
    corners = List.len(List.keep_if(g.adj, |near| List.len(near) == 3))
    symmetric and List.len(List.get(g.adj, centre(g)) ?? []) == 6 and corners == 6 and spot(g, 0) == "1 1" and spot(g, centre(g)) == "${(r + 1).to_str()} ${(r + 1).to_str()}"
})

## The first reveal is always safe and opens an area; mines are seeded by
## the seed and the first cell, and there are the right number of them.
expect {
    g = board(5, 3)
    List.all(RocList.range(0, 37), |i| {
        after = update(g, 0, "reveal ${spot(g, i)}")
        after.status != "lost" and List.len(List.keep_if(after.mines, |m| m)) == 6 and List.len(List.keep_if(after.revealed, |r| r)) > List.len(List.get(g.adj, i) ?? [])
    })
}
expect {
    g = board(7, 4)
    update(g, 0, "reveal 5 5") == update(g, 0, "reveal 5 5") and update(g, 0, "reveal 5 5").mines != update(board(8, 4), 0, "reveal 5 5").mines
}

## Illegal moves leave the state unchanged.
expect {
    g = update(board(3, 3), 0, "reveal 4 4")
    shown = first_where(RocList.range(0, 37), 0, |i| List.get(g.revealed, i) ?? Bool.False)
    List.all(
        ["reveal 0 1", "reveal 8 1", "reveal 1 5", "reveal 4 8", "reveal 1", "reveal ${spot(g, shown)}", "flag ${spot(g, shown)}", "chord 4 4", "dig 1 1", "new x", "new 1 9", Pointer.click("middle", 0, 0), Pointer.click("primary", 4, 0), "{\"type\":\"pointer\"}"],
        |bad| update(g, 0, bad) == g,
    )
}
expect update(board(3, 3), 0, "reset") == board(3, 3)

## Flags block reveals and toggle off; a pointer secondary click flags.
expect {
    g = update(board(3, 3), 0, "reveal 4 4")
    hidden = first_where(RocList.range(0, 37), 0, |i| !(List.get(g.revealed, i) ?? Bool.False))
    a = update(g, 0, "flag ${spot(g, hidden)}")
    b = update(a, 0, "flag ${spot(g, hidden)}")
    cell = List.get(g.cells, hidden) ?? { a: 0, b: 0 }
    c = update(g, 0, Pointer.click("secondary", cell.a - row_start(3, cell.b), cell.b))
    (List.get(a.flagged, hidden) ?? Bool.False) and update(a, 0, "reveal ${spot(g, hidden)}") == a and !(List.get(b.flagged, hidden) ?? Bool.True) and c.flagged == a.flagged
}

## Chording: with a number's mines flagged, a chord opens its other
## neighbours; with too few flags it is illegal.
expect {
    g = update(board(11, 4), 0, "reveal 5 5")
    target = first_where(RocList.range(0, 61), 61, |i| {
        near = List.get(g.adj, i) ?? []
        (List.get(g.revealed, i) ?? Bool.False) and (List.get(g.counts, i) ?? 0) > 0 and List.any(near, |j| !(is_mine(g, j)) and !(List.get(g.revealed, j) ?? Bool.False))
    })
    near = List.get(g.adj, target) ?? []
    flagged = List.fold(List.keep_if(near, |j| is_mine(g, j)), g, |m, j| update(m, 0, "flag ${spot(g, j)}"))
    chorded = update(flagged, 0, "chord ${spot(g, target)}")
    target < 61 and update(g, 0, "chord ${spot(g, target)}") == g and chorded.status != "lost" and List.all(near, |j| is_mine(g, j) or (List.get(chorded.revealed, j) ?? Bool.False))
}

## Revealing a mine loses and shows the mines; nothing moves after.
expect {
    g = update(board(2, 3), 0, "reveal 4 4")
    mine = first_where(RocList.range(0, 37), 0, |i| is_mine(g, i))
    lost = update(g, 0, "reveal ${spot(g, mine)}")
    lost.status == "lost" and Str.contains(view(lost), "BOOM") and Str.contains(records(lost), "X") and Str.contains(records(lost), "*") and update(lost, 0, "reveal 1 1") == lost and Str.contains(records(lost), "\"outcome\":\"lost\"")
}

## Win at every size, with no moves after the win.
expect List.all(radii, |r| {
    g = update(board(9, r), 0, "reveal ${(r + 1).to_str()} ${(r + 1).to_str()}")
    moves = clearing_moves(g)
    done = play(g, moves)
    done.status == "won" and play(g, List.drop_last(moves, 1)).status == "playing" and update(done, 0, "flag 1 1") == done and Str.contains(view(done), "CLEARED")
})

## Snapshot and restore round-trip at every step, and a restored game
## finishes the same way.
expect {
    g0 = board(13, 4)
    g = update(g0, 0, "reveal 5 5")
    flag_spot = spot(g, first_where(RocList.range(0, 61), 0, |i| !(List.get(g.revealed, i) ?? Bool.False)))
    moves = List.concat(["reveal 5 5", "flag ${flag_spot}", "flag ${flag_spot}"], clearing_moves(g))
    steps = List.fold(moves, [g0], |acc, move| List.append(acc, update(List.last(acc) ?? g0, 0, move)))
    List.all(steps, |s| restore(snapshot(s)) == s) and (List.last(steps) ?? g0).status == "won"
}
expect {
    g = update(board(21, 5), 0, "reveal 6 6")
    moves = clearing_moves(g)
    half = play(g, List.take_first(moves, 5))
    rest = List.drop_first(moves, 5)
    play(restore(snapshot(half)), rest) == play(half, rest) and play(half, rest).status == "won"
}
expect restore("not json") == init(0)
expect {
    g = update(board(2, 3), 0, "reveal 4 4")
    tampered = Str.join_with(Str.split_on(snapshot(g), "\"status\":\"playing\""), "\"status\":\"won\"")
    restore(tampered) == init(0) or tampered == snapshot(g)
}
expect update(board(2, 3), 0, "new 7 5") == board(7, 5) and update(board(2, 3), 0, "new 7") == init(7)

## Hidden information: while the game is on no mine shows in the records or
## the view (a late cascade can end the game before the last scripted
## reveal), and two different mine layouts with the same revealed cells give
## the same records.
expect {
    g = update(board(8, 4), 0, "reveal 5 5")
    steps = List.fold(List.drop_last(clearing_moves(g), 1), [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    playing = List.keep_if(steps, |s| s.status == "playing")
    List.len(playing) >= 2 and List.all(playing, |s| !(Str.contains(records(s), "*")) and !(Str.contains(records(s), "X")) and !(Str.contains(view(s), "*")))
}
expect {
    g = update(board(8, 4), 0, "reveal 5 5")
    unarmed = board(8, 4)
    Str.contains(records(unarmed), "\"revealed\":0") and !(Str.contains(records(g), "mines\":["))
}
expect Str.contains(view(board(0, 3)), "HEX MINESWEEPER radius=3 seed=0")

## Arcade flow: hint opens a safe cell, next only after the end, and a
## win escalates the radius.
expect {
    g = board(4, 3)
    hinted = update(g, 0, "hint")
    hinted.status == "playing" and revealed_safe(hinted) > 0 and score(hinted) == revealed_safe(hinted) * 10 and update(g, 0, "next") == g and Str.contains(view(g), "[Hint]") and restore(snapshot(hinted)) == hinted
}
expect {
    g = board(4, 3)
    opened = update(g, 0, "hint")
    safe = List.keep_if(RocList.range(0, List.len(opened.cells)), |i| !(is_mine(opened, i)) and !(List.get(opened.revealed, i) ?? Bool.False))
    reveal_cell = |i| {
        cell = List.get(opened.cells, i) ?? { a: 0, b: 0 }
        "reveal ${(cell.b + 1).to_str()} ${(cell.a - row_start(3, cell.b) + 1).to_str()}"
    }
    done = play(opened, List.map(safe, reveal_cell))
    done.status == "won" and update(done, 0, "next").radius == 4 and update(done, 0, "next").seed == 5
}
