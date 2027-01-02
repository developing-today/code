import lib.RocNum
import lib.RocJson
import lib.Pointer
import lib.RocList
import lib.RocText
import rng.Rng
import primitives.Cohort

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
## malformed, no change, or any move after the end) leaves the board
## unchanged and sets a rejection notice explaining why. Hints reveal a
## safe cell but are capped and cost score, so they cannot clear a board
## alone. `next` after a win grows the board, then adds mines past the
## largest radius; `reset` keeps the size and mine count but deals a
## fresh seed, so a memorised layout cannot be farmed.

Model : {
    difficulty : Str,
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
    extra : U64,
    hints : U64,
    notice : Str,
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

## Mines per board: 6 of 37 cells, 10 of 61 and 16 of 91, plus any
## escalation mines earned past the largest radius.
mine_count : U64 -> U64
mine_count = |radius| if radius == 3 { 6 } else if radius == 4 { 10 } else { 16 }

mine_total : Model -> U64
mine_total = |model| mine_count(model.radius) + model.extra

## Escalation cap: at most 12 extra mines (28 on the largest board).
max_extra : U64
max_extra = 12

## Hints per board, and the score each one costs.
hint_limit : U64
hint_limit = 3

hint_cost : U64
hint_cost = 100

## ---- board -----------------------------------------------------------------------

## A fresh board; the seed also picks the size, so every size is reachable
## from the seed alone. `new <seed> <radius>` picks it directly.
init : U64 -> Model
init = |seed| board(seed, List.get(radii, seed % List.len(radii)) ?? 3)

board : U64, U64 -> Model
board = |seed, radius| board_with(seed, radius, 0)

board_with : U64, U64, U64 -> Model
board_with = |seed, radius, extra| {
    span = 2 * radius + 1
    cells = List.fold(RocList.range(0, span), [], |acc, b| List.concat(acc, List.map(List.keep_if(RocList.range(0, span), |a| in_board(radius, a, b)), |a| { a, b })))
    n = List.len(cells)
    adj = List.map(cells, |cell| neighbour_indices(cells, radius, cell))
    {
        difficulty: "normal",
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
        extra,
        hints: 0,
        notice: "",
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
row_len = |radius, b| 2 * radius + 1 - RocNum.abs_diff(b, radius)

row_start : U64, U64 -> U64
row_start = |radius, b| if b < radius { radius - b } else { 0 }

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
    chosen = List.take_first(order, mine_total(model))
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

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(parts) =>
            if parts.before == "difficulty" or parts.before == "DIFFICULTY" or parts.before == "Difficulty" {
                match Cohort.parse_difficulty(parts.after) {
                    Ok(d) => if d == "easy" or d == "normal" or d == "hard" { Ok(d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    match id_parse_diff_cmd(ev) {
        Ok(d) => { ..m, difficulty: d }
        Err(_) => {
            next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and next.difficulty == "normal" {
                { ..next, difficulty: m.difficulty }
            } else {
                next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = RocText.lowercase(List.get(args, 0) ?? "")
    verb = canonical(command)
    if command == "" {
        reject(model, "Type a command: reveal|flag|chord <row> <place>, hint, next, reset, help, or new <seed> [3|4|5].")
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else if command == "hint" or command == "h" {
        if List.len(args) == 1 { hint_move(model) } else { reject(model, "Rejected: hint takes no arguments - type hint.") }
    } else if command == "next" or command == "n" or command == "continue" {
        if List.len(args) != 1 {
            reject(model, "Rejected: next takes no arguments - type next.")
        } else if model.status == "won" {
            next_after_win(model)
        } else if model.status == "lost" {
            { ..board_with(model.seed + 1, model.radius, model.extra), notice: "Rematch: same radius ${model.radius.to_str()} and ${mine_total(model).to_str()} mines, fresh seed ${(model.seed + 1).to_str()}." }
        } else {
            reject(model, "Next is locked until this board is won or lost - reveal every safe cell first.")
        }
    } else if command == "reset" or command == "restart" or command == "retry" {
        if List.len(args) != 1 {
            reject(model, "Rejected: reset takes no arguments - type reset.")
        } else if List.is_empty(model.history) {
            reject(model, "Already a fresh board - reveal a cell, or type new <seed> [3|4|5] for another setup.")
        } else {
            { ..board_with(model.seed + 1, model.radius, model.extra), notice: "Restarted: same radius ${model.radius.to_str()} and ${mine_total(model).to_str()} mines, fresh seed ${(model.seed + 1).to_str()}; score and hints reset." }
        }
    } else if command == "help" or command == "?" {
        reject(model, "Commands: reveal|flag|chord <row> <place> (aliases r|f|c), hint (max ${hint_limit.to_str()}, -${hint_cost.to_str()} pts each), next after a win or loss, reset (same size and mines, fresh seed), new <seed> [3|4|5]. Case does not matter.")
    } else if command == "new" {
        if List.len(args) == 2 or List.len(args) == 3 {
            new_game(model, List.get(args, 1) ?? "", List.get(args, 2) ?? "")
        } else {
            reject(model, "Rejected: type new <seed> or new <seed> <3|4|5>.")
        }
    } else if verb == "reveal" or verb == "flag" or verb == "chord" {
        if List.len(args) == 3 {
            apply_move(model, "${verb} ${List.get(args, 1) ?? ""} ${List.get(args, 2) ?? ""}")
        } else {
            reject(model, "Rejected: type ${verb} <row> <place>, for example ${verb} 1 1.")
        }
    } else {
        reject(model, "Unknown command '${command}'. Type help, or reveal|flag|chord <row> <place>, hint, next, reset.")
    }
}

## Short aliases, canonicalised before recording so history and snapshots
## only ever hold reveal, flag, chord and hint.
canonical : Str -> Str
canonical = |command| {
    if command == "r" or command == "dig" or command == "open" {
        "reveal"
    } else if command == "f" or command == "mark" {
        "flag"
    } else if command == "c" {
        "chord"
    } else {
        command
    }
}

## Leave the board untouched and say why.
reject : Model, Str -> Model
reject = |model, message| { ..model, notice: message }

## Winning grows the radius first, then adds mines past the largest
## radius up to the cap, so Next keeps escalating.
next_after_win : Model -> Model
next_after_win = |model| {
    if model.radius < 5 {
        fresh = board_with(model.seed + 1, model.radius + 1, model.extra)
        { ..fresh, notice: "Next board: radius ${fresh.radius.to_str()} with ${mine_total(fresh).to_str()} mines, fresh seed ${fresh.seed.to_str()}." }
    } else if model.extra < max_extra {
        fresh = board_with(model.seed + 1, model.radius, model.extra + 2)
        { ..fresh, notice: "Next board: radius ${fresh.radius.to_str()} with ${mine_total(fresh).to_str()} mines (+2 danger), fresh seed ${fresh.seed.to_str()}." }
    } else {
        fresh = board_with(model.seed + 1, model.radius, model.extra)
        { ..fresh, notice: "MAX DANGER held: radius ${fresh.radius.to_str()} with ${mine_total(fresh).to_str()} mines, fresh seed ${fresh.seed.to_str()}." }
    }
}

## Safe cells revealed so far.
revealed_safe : Model -> U64
revealed_safe = |model| List.len(List.keep_if(RocList.range(0, List.len(model.cells)), |i| (List.get(model.revealed, i) ?? Bool.False) and !(is_mine(model, i))))

## Live arcade score: 10 per safe cell opened, a clear bonus that grows
## with escalation mines, minus the cost of every hint used.
score : Model -> U64
score = |model| {
    gross = revealed_safe(model) * 10 + (if model.status == "won" { 500 + model.extra * 50 } else { 0 })
    cost = model.hints * hint_cost
    if gross >= cost { gross - cost } else { 0 }
}

## Hint: reveal one safe cell - a frontier cell touching a revealed
## number when there is one, otherwise the first hidden safe cell (the
## centre before the first reveal, so mines arm around it). Capped and
## costly, and recorded as "hint" in the history so a snapshot cannot
## edit the hint count away without breaking its board check.
hint_move : Model -> Model
hint_move = |model| {
    if model.status != "playing" {
        reject(model, "Game over: no hints now - type next for the next board or reset to restart this size.")
    } else if model.hints >= hint_limit {
        reject(model, "No hints left (${hint_limit.to_str()} used on this board) - read the numbers, flag the mines, and chord.")
    } else {
        hidden_safe = List.keep_if(RocList.range(0, List.len(model.cells)), |i| !(List.get(model.revealed, i) ?? Bool.False) and !(List.get(model.flagged, i) ?? Bool.False) and !(is_mine(model, i)))
        frontier = List.keep_if(hidden_safe, |i| List.any(List.get(model.adj, i) ?? [], |j| List.get(model.revealed, j) ?? Bool.False))
        target = if List.is_empty(model.mines) {
            centre(model)
        } else {
            List.first(frontier) ?? (List.first(hidden_safe) ?? List.len(model.cells))
        }
        if target >= List.len(model.cells) {
            reject(model, "No safe cell left to hint - every hidden cell is flagged or a mine.")
        } else {
            match next_state(model, "reveal ${spot_of(model, target)}") {
                Ok(next) => { ..next, history: List.append(model.history, "hint"), hints: model.hints + 1, notice: "Hint ${(model.hints + 1).to_str()}/${hint_limit.to_str()} (-${hint_cost.to_str()} pts): revealed ${spot_of(model, target)}." }
                Err(_) => reject(model, "Hint could not be applied here - try reveal <row> <place>.")
            }
        }
    }
}

## Row and place text for a cell index.
spot_of : Model, U64 -> Str
spot_of = |model, i| {
    cell = List.get(model.cells, i) ?? { a: 0, b: 0 }
    "${(cell.b + 1).to_str()} ${(cell.a - row_start(model.radius, cell.b) + 1).to_str()}"
}

new_game : Model, Str, Str -> Model
new_game = |model, seed_text, radius_text| match U64.from_str(seed_text) {
    Ok(seed) =>
        if radius_text == "" {
            init(seed)
        } else {
            match U64.from_str(radius_text) {
                Ok(r) => if List.contains(radii, r) { board(seed, r) } else { reject(model, "Rejected: radius must be 3, 4 or 5 - type new <seed> <3|4|5>.") }
                Err(_) => reject(model, "Rejected: radius must be 3, 4 or 5 - type new <seed> <3|4|5>.")
            }
        }
    Err(_) => reject(model, "Rejected: seed must be a whole number - type new <seed> [3|4|5].")
}

## Apply one canonical move and record it, or return the model unchanged.
apply_move : Model, Str -> Model
apply_move = |model, move| {
    if move == "hint" {
        hint_move(model)
    } else if model.status != "playing" {
        reject(model, "Game over: '${move}' does nothing now - type next for the next board or reset to restart this size.")
    } else {
        match next_state(model, move) {
            Ok(next) => { ..next, history: List.append(model.history, move), notice: "" }
            Err(_) => reject(model, "Rejected: '${move}' is not legal here - check the row and place, flags block reveals, and chord needs a revealed number whose flags match it.")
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
        coords = "${(tap.y + 1).to_str()} ${(tap.x + 1).to_str()}"
        i = cell_at(model, (tap.y + 1).to_str(), (tap.x + 1).to_str())
        if !(tap.release and tap.is_click) {
            model
        } else if !valid {
            reject(model, "Rejected click: use a primary click to reveal or chord, a secondary click to flag.")
        } else if i >= List.len(model.cells) {
            reject(model, "Rejected click: that square is off the board.")
        } else if button == "secondary" {
            apply_move(model, "flag ${coords}")
        } else if List.get(model.revealed, i) ?? Bool.False {
            apply_move(model, "chord ${coords}")
        } else {
            apply_move(model, "reveal ${coords}")
        }
    }
    Err(_) => reject(model, "Rejected: that input was not a command or a click - type help.")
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
    mines = mine_total(model)
    left = if flags >= mines { 0 } else { mines - flags }
    safe_left = List.len(model.cells) - mines - revealed_safe(model)
    moves = List.len(model.history).to_str()
    if model.status == "won" {
        "CLEARED in ${moves} moves - score ${score(model).to_str()} - type next for a bigger, more dangerous board"
    } else if model.status == "lost" {
        "BOOM: a mine went off after ${moves} moves - score ${score(model).to_str()} - type next for a rematch at this danger"
    } else if flags > mines {
        "Score ${score(model).to_str()} - mines left 0 (over-flagged by ${(flags - mines).to_str()}) - safe left ${safe_left.to_str()} - hints ${model.hints.to_str()}/${hint_limit.to_str()} - moves ${moves}"
    } else {
        "Score ${score(model).to_str()} - mines left ${left.to_str()} - safe left ${safe_left.to_str()} - flags ${flags.to_str()} - hints ${model.hints.to_str()}/${hint_limit.to_str()} - moves ${moves}"
    }
}

## What can kill the player right now, in one line.
danger_line : Model -> Str
danger_line = |model| {
    flags = List.len(List.keep_if(model.flagged, |f| f))
    mines = mine_total(model)
    frontier = List.len(List.keep_if(RocList.range(0, List.len(model.cells)), |i| !(List.get(model.revealed, i) ?? Bool.False) and !(List.get(model.flagged, i) ?? Bool.False) and List.any(List.get(model.adj, i) ?? [], |j| List.get(model.revealed, j) ?? Bool.False)))
    if model.status == "won" {
        "DANGER cleared: every mine is accounted for - Next raises the danger."
    } else if model.status == "lost" {
        "DANGER: mines are shown as *, the one that went off as X - Next rematches this danger on a fresh seed."
    } else if flags > mines {
        "DANGER: over-flagged by ${(flags - mines).to_str()} - some flags must be wrong, and chording now can detonate a mine."
    } else if List.is_empty(model.mines) {
        "DANGER: ${mines.to_str()} mines arm on the first reveal, never on it or its neighbours - the centre is a strong opener."
    } else if flags == mines {
        "DANGER: every mine is flagged if the flags are right - chord numbers to finish, but one wrong flag can detonate a mine."
    } else {
        "DANGER: ${frontier.to_str()} hidden cells touch revealed numbers and ${(mines - flags).to_str()} mines are still unflagged - a wrong reveal ends the game."
    }
}

view : Model -> Str
view = |model| {
    lines = List.map_with_index(row_chars(model), |chars, b| {
        indent = Str.join_with(List.repeat(" ", RocNum.abs_diff(b, model.radius)), "")
        "${RocText.pad_left((b + 1).to_str(), 2)} ${indent}${Str.join_with(chars, " ")}"
    })
    title = "HEX MINESWEEPER radius=${model.radius.to_str()} seed=${model.seed.to_str()} mines=${mine_total(model).to_str()}"
    goal = "GOAL: reveal all ${(List.len(model.cells) - mine_total(model)).to_str()} safe cells without hitting a mine; a number counts the mines next to it."
    buttons = "Buttons: [Hint] [Next] [Reset] [Help]"
    help = "Commands: reveal|flag|chord <row> <place> (aliases r|f|c), hint, next, reset, help, new <seed> [3|4|5] - case-insensitive, button labels work as typed."
    notice_lines = if model.notice == "" { [] } else { ["Notice: ${model.notice}"] }
    Str.join_with(List.concat(List.concat(List.concat([title, goal], lines), [status_line(model), danger_line(model)]), List.concat(notice_lines, [buttons, help])), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## The public projection: the board as the player sees it. Mines appear
## only once the game has ended.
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
id_raw_records = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("hex-minesweeper") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "radius", value: RocJson.Number(model.radius.to_str()) },
        { key: "mines", value: RocJson.Number(mine_total(model).to_str()) },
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

## Canonical complete state: seed, radius and escalation mines fix the
## board and the mines follow from the first reveal in the history. The
## board and status are kept as checks. Extra fields are additive only:
## a plain board snapshots byte-identically to the legacy form, "extra"
## carries a "check" binding it to the rest of the state so it cannot be
## edited down on its own, "notice" preserves rejection feedback, and
## hints live in the history itself, so editing them out breaks the
## board check.
snapshot_check : Model -> U64
snapshot_check = |model| {
    status_code = if model.status == "won" { 2 } else if model.status == "lost" { 1 } else { 0 }
    fields = [model.seed, model.radius, model.extra, model.hints, List.len(model.history), revealed_safe(model), List.len(List.keep_if(model.flagged, |f| f)), status_code]
    List.fold(fields, 11400714819323198485, |h, value| Rng.step(U64.bitwise_xor(h, value)))
}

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
    base = [
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "radius", value: RocJson.Number(model.radius.to_str()) },
        { key: "history", value: RocJson.from_strings(model.history) },
        { key: "board", value: RocJson.from_strings(board_rows(model)) },
        { key: "status", value: RocJson.String(model.status) },
    ]
    extra_fields = if model.extra == 0 {
        []
    } else {
        [
            { key: "extra", value: RocJson.Number(model.extra.to_str()) },
            { key: "check", value: RocJson.Number(snapshot_check(model).to_str()) },
        ]
    }
    notice_fields = if model.notice == "" { [] } else { [{ key: "notice", value: RocJson.String(model.notice) }] }
    RocJson.encode_or(RocJson.Object(List.concat(List.concat(base, extra_fields), notice_fields)), "{}")
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        radius = RocJson.get_number_u64_or(doc, "radius", 0)
        extra = RocJson.get_number_u64_or(doc, "extra", 0)
        well_formed = RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed") and List.contains(radii, radius) and extra <= max_extra and (extra == 0 or RocJson.has_number_u64(doc, "check"))
        if !well_formed {
            init(0)
        } else {
            base = board_with(RocJson.get_number_u64_or(doc, "seed", 0), radius, extra)
            replayed = List.fold(RocJson.get_strings_or(doc, "history", []), { model: base, ok: Bool.True }, |acc, move| {
                next = apply_move(acc.model, move)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            m = replayed.model
            check_ok = if RocJson.has_number_u64(doc, "check") {
                RocJson.get_number_u64_or(doc, "check", 0) == snapshot_check(m)
            } else {
                extra == 0
            }
            consistent = replayed.ok and check_ok and RocJson.get_strings_or(doc, "board", []) == board_rows(m) and RocJson.get_string_or(doc, "status", "") == m.status
            if consistent { { ..m, notice: RocJson.get_string_or(doc, "notice", "") } } else { init(0) }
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

## Illegal moves leave the board unchanged and set a rejection notice;
## a pointer event that is not a click stays silent.
expect {
    g = update(board(3, 3), 0, "reveal 4 4")
    shown = first_where(RocList.range(0, 37), 0, |i| List.get(g.revealed, i) ?? Bool.False)
    List.all(
        ["reveal 0 1", "reveal 8 1", "reveal 1 5", "reveal 4 8", "reveal 1", "reveal ${spot(g, shown)}", "flag ${spot(g, shown)}", "chord 4 4", "bogus 1 1", "new x", "new 1 9", Pointer.click("middle", 0, 0), Pointer.click("primary", 4, 0)],
        |bad| {
            after = update(g, 0, bad)
            after.revealed == g.revealed and after.flagged == g.flagged and after.history == g.history and after.status == g.status and after.notice != ""
        },
    ) and update(g, 0, "{\"type\":\"pointer\"}") == g
}
expect {
    fresh = update(board(3, 3), 0, "reset")
    fresh.seed == 3 and fresh.radius == 3 and List.is_empty(fresh.history) and Str.contains(fresh.notice, "Already a fresh board")
}

## Flags block reveals and toggle off; a pointer secondary click flags.
expect {
    g = update(board(3, 3), 0, "reveal 4 4")
    hidden = first_where(RocList.range(0, 37), 0, |i| !(List.get(g.revealed, i) ?? Bool.False))
    a = update(g, 0, "flag ${spot(g, hidden)}")
    b = update(a, 0, "flag ${spot(g, hidden)}")
    cell = List.get(g.cells, hidden) ?? { a: 0, b: 0 }
    c = update(g, 0, Pointer.click("secondary", cell.a - row_start(3, cell.b), cell.b))
    blocked = update(a, 0, "reveal ${spot(g, hidden)}")
    (List.get(a.flagged, hidden) ?? Bool.False) and blocked.revealed == a.revealed and blocked.history == a.history and blocked.notice != "" and !(List.get(b.flagged, hidden) ?? Bool.True) and c.flagged == a.flagged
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
    early = update(g, 0, "chord ${spot(g, target)}")
    target < 61 and early.revealed == g.revealed and early.history == g.history and early.notice != "" and chorded.status != "lost" and List.all(near, |j| is_mine(g, j) or (List.get(chorded.revealed, j) ?? Bool.False))
}

## Revealing a mine loses and shows the mines; nothing moves after.
expect {
    g = update(board(2, 3), 0, "reveal 4 4")
    mine = first_where(RocList.range(0, 37), 0, |i| is_mine(g, i))
    lost = update(g, 0, "reveal ${spot(g, mine)}")
    after = update(lost, 0, "reveal 1 1")
    lost.status == "lost" and Str.contains(view(lost), "BOOM") and Str.contains(records(lost), "X") and Str.contains(records(lost), "*") and after.revealed == lost.revealed and after.history == lost.history and Str.contains(after.notice, "Game over") and Str.contains(records(lost), "\"outcome\":\"lost\"")
}

## Win at every size, with no moves after the win.
expect List.all(radii, |r| {
    g = update(board(9, r), 0, "reveal ${(r + 1).to_str()} ${(r + 1).to_str()}")
    moves = clearing_moves(g)
    done = play(g, moves)
    after = update(done, 0, "flag 1 1")
    done.status == "won" and play(g, List.drop_last(moves, 1)).status == "playing" and after.flagged == done.flagged and after.history == done.history and Str.contains(after.notice, "Game over") and Str.contains(view(done), "CLEARED")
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

## Arcade flow: hint opens a safe cell at a score cost, next only after
## the end, and a win escalates the radius.
expect {
    g = board(4, 3)
    hinted = update(g, 0, "hint")
    gross = revealed_safe(hinted) * 10
    locked = update(g, 0, "next")
    hinted.status == "playing" and revealed_safe(hinted) > 0 and hinted.hints == 1 and hinted.history == ["hint"] and score(hinted) == (if gross >= hint_cost { gross - hint_cost } else { 0 }) and locked.history == g.history and Str.contains(locked.notice, "locked") and Str.contains(view(g), "Buttons: [Hint] [Next] [Reset] [Help]") and restore(snapshot(hinted)) == hinted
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

## Buttons and aliases: the verbatim button row renders with the goal and
## danger lines, every label works exactly as typed, commands are
## case-insensitive, and r/f/c alias reveal/flag/chord.
expect {
    g = board(4, 3)
    opened = update(g, 0, "reveal 4 4")
    hidden = first_where(RocList.range(0, 37), 0, |i| !(List.get(opened.revealed, i) ?? Bool.False))
    Str.contains(view(g), "Buttons: [Hint] [Next] [Reset] [Help]")
    and Str.contains(view(g), "GOAL: reveal all 31 safe cells")
    and Str.contains(view(g), "DANGER:")
    and update(g, 0, "Hint") == update(g, 0, "hint")
    and update(g, 0, "HINT") == update(g, 0, "hint")
    and Str.contains(update(g, 0, "Help").notice, "Commands:")
    and update(g, 0, "R 4 4") == opened
    and update(opened, 0, "F ${spot(opened, hidden)}") == update(opened, 0, "flag ${spot(opened, hidden)}")
    and update(opened, 0, "c 4 4").notice == update(opened, 0, "chord 4 4").notice
}

## Invalid input is never silent: unknown commands, bad arity and empty
## input all leave the board alone and explain themselves.
expect {
    g = update(board(4, 3), 0, "reveal 4 4")
    List.all(
        ["", "bogus", "hint extra", "next now", "reset please", "new", "new 1 2 3", "reveal", "flag 1", "chord a b"],
        |bad| {
            after = update(g, 0, bad)
            after.revealed == g.revealed and after.history == g.history and after.status == g.status and after.notice != "" and Str.contains(view(after), "Notice:")
        },
    )
}

## Hints are capped: a board that has spent its hints refuses another,
## and hinting never records a free reveal in the history.
expect {
    spent = { ..board(4, 5), hints: hint_limit }
    refused = update(spent, 0, "hint")
    hinted = update(board(4, 5), 0, "hint")
    refused.history == spent.history and Str.contains(refused.notice, "No hints left") and hinted.hints == 1 and hinted.history == ["hint"] and hinted.status == "playing"
}

## Reset preserves the setup (radius and escalation mines) but deals a
## fresh seed, so a memorised layout cannot be replayed for a free win;
## new starts clean at the base mine count.
expect {
    g = { ..update(board_with(2, 5, 4), 0, "reveal 6 6"), hints: 2 }
    restarted = update(g, 0, "Reset")
    restarted.radius == 5 and restarted.extra == 4 and restarted.seed == 3 and restarted.hints == 0 and List.is_empty(restarted.history) and restarted.status == "playing" and update(g, 0, "new 7 5").extra == 0 and Str.contains(restarted.notice, "Restarted")
}

## Next escalates past the largest radius by adding mines up to the cap,
## a loss rematches at the same danger, and neither is a dead end.
expect {
    won_big = { ..board(9, 5), status: "won" }
    escalated = update(won_big, 0, "Next")
    maxed = update({ ..board_with(9, 5, max_extra), status: "won" }, 0, "next")
    rematch = update({ ..board_with(9, 5, 4), status: "lost" }, 0, "next")
    escalated.radius == 5 and escalated.extra == 2 and escalated.seed == 10 and Str.contains(records(escalated), "\"mines\":18") and Str.contains(view(escalated), "mines=18")
    and maxed.extra == max_extra and Str.contains(maxed.notice, "MAX DANGER")
    and rematch.radius == 5 and rematch.extra == 4 and rematch.seed == 10 and rematch.status == "playing"
}

## A full win to completion, then Next deals a bigger playable board.
expect {
    g = update(board(9, 3), 0, "reveal 4 4")
    done = play(g, clearing_moves(g))
    bigger = update(done, 0, "next")
    done.status == "won" and score(done) >= 500 and bigger.radius == 4 and bigger.status == "playing" and update(bigger, 0, "reveal 5 5").status == "playing"
}

## A full loss to completion: hints and moves are refused with a notice,
## and Next rematches the same danger on a fresh, playable board.
expect {
    g = update(board(2, 3), 0, "reveal 4 4")
    mine = first_where(RocList.range(0, 37), 0, |i| is_mine(g, i))
    lost = update(g, 0, "reveal ${spot(g, mine)}")
    rematch = update(lost, 0, "next")
    lost.status == "lost" and Str.contains(update(lost, 0, "hint").notice, "Game over") and rematch.radius == 3 and rematch.seed == 3 and rematch.status == "playing" and update(rematch, 0, "reveal 4 4").status != "lost"
}

## Danger feedback: over-flagging is called out in the view.
expect {
    g = play(board(4, 3), ["flag 1 1", "flag 1 2", "flag 1 3", "flag 1 4", "flag 2 1", "flag 2 2", "flag 2 3"])
    g.status == "playing" and Str.contains(view(g), "over-flagged by 1") and Str.contains(view(g), "DANGER: over-flagged")
}

## Legacy snapshots are byte-identical and still restore; the additive
## fields only appear when they carry something.
expect {
    legacy = "{\"version\":1,\"seed\":0,\"radius\":3,\"history\":[],\"board\":[\"####\",\"#####\",\"######\",\"#######\",\"######\",\"#####\",\"####\"],\"status\":\"playing\"}"
    snapshot(board(0, 3)) == legacy and restore(legacy) == board(0, 3)
}

## Snapshot forgery: escalation mines cannot be edited down without the
## check, and a hint cannot be edited out of the history.
expect {
    escalated = board_with(9, 5, 2)
    forged_extra = Str.join_with(Str.split_on(snapshot(escalated), "\"extra\":2"), "\"extra\":0")
    hinted = update(board(4, 3), 0, "hint")
    forged_hint = Str.join_with(Str.split_on(snapshot(hinted), "\"hint\""), "\"flag 1 1\"")
    restore(snapshot(escalated)) == escalated and restore(forged_extra) == init(0) and restore(forged_hint) == init(0)
}

# Oracle (R4.16): selectable difficulty updates emitted Cohort fields in records().
expect {
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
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
