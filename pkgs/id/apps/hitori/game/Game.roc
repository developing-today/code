import lib.RocJson
import lib.Pointer
import lib.RocList
import lib.RocText
import rng.Rng
import primitives.Cohort

## Hitori: shade cells of a square digit grid so that
## - no digit repeats among the unshaded cells of any row or column,
## - no two shaded cells touch side by side, and
## - the unshaded cells stay connected side by side.
##
## Cells are row-major indices; text commands use 1-based rows and columns.
## The seed fixes the deal. A Latin square (every digit once per row and
## column) is built by seeded row, column and digit shuffles. A shading is
## grown in a seeded cell order, keeping shaded cells apart and the rest
## connected, and each shaded cell's digit is replaced by a copy of another
## digit in its row or column, so the grid is full of repeats to resolve.
## Any shading that meets the three rules wins; the generator's shading is
## one such answer and never appears in the view or the records.
##
## Every move is a pure transition. An illegal move (out of range,
## malformed, no change, or any move after the win or the loss) changes
## nothing but the feedback notice, which reports ERROR and why. A move
## budget makes the board losable: spent moves are never refunded by
## undo, hints are capped per attempt, and reset keeps the cumulative
## hint count and attempt count, so learning the board and restarting
## cannot farm a clean score.

Model : {
    difficulty : Str,
    seed : U64,
    size : U64,
    digits : List(U64),
    answer : List(Bool),
    marks : List(U64),
    selected : U64,
    history : List(Str),
    won : Bool,
    hints : U64,
    hints_used : U64,
    spent : U64,
    attempts : U64,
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

## Cell marks: plain, shaded (black) or circled (kept white).
plain : U64
plain = 0

shaded : U64
shaded = 1

circled : U64
circled = 2

sizes : List(U64)
sizes = [5, 6, 7, 8]

## ---- seeded randomness ---------------------------------------------------------

## Xorshift64; a zero state is replaced so the sequence never sticks at 0.

## Fisher-Yates shuffle driven by the generator.
shuffle : List(U64), U64 -> { items : List(U64), state : U64 }
shuffle = |items, state| {
    n = List.len(items)
    List.fold(RocList.range(0, n), { items, state }, |acc, k| {
        i = n - 1 - k
        if i == 0 {
            acc
        } else {
            s = Rng.step(acc.state)
            j = s % (i + 1)
            { items: swap(acc.items, i, j), state: s }
        }
    })
}

swap : List(U64), U64, U64 -> List(U64)
swap = |list, i, j| {
    a = List.get(list, i) ?? 0
    b = List.get(list, j) ?? 0
    RocList.replace_at(RocList.replace_at(list, i, b), j, a)
}

## ---- deal ------------------------------------------------------------------------

## A fresh game: the seed also picks the size, so every size is reachable
## from the seed alone. `new <seed> <size>` picks it directly.
init : U64 -> Model
init = |seed| deal(seed, List.get(sizes, seed % List.len(sizes)) ?? 5)

deal : U64, U64 -> Model
deal = |seed, n| {
    state0 = Rng.step(U64.bitwise_xor(seed, 11400714819323198485))
    rows = shuffle(RocList.range(0, n), state0)
    cols = shuffle(RocList.range(0, n), rows.state)
    labels = shuffle(RocList.range(1, n + 1), cols.state)
    latin = List.map(RocList.range(0, n * n), |i| {
        r = List.get(rows.items, i / n) ?? 0
        c = List.get(cols.items, i % n) ?? 0
        List.get(labels.items, (r + c) % n) ?? 1
    })
    order = shuffle(RocList.range(0, n * n), labels.state)
    answer = List.fold(order.items, List.repeat(Bool.False, n * n), |acc, i| {
        trial = set_bool(acc, i, Bool.True)
        if List.any(neighbours(n, i), |j| List.get(acc, j) ?? Bool.False) or !(connected(n, trial)) { acc } else { trial }
    })
    digits = List.fold(RocList.range(0, n * n), { digits: latin, state: order.state }, |acc, i| {
        if !(List.get(answer, i) ?? Bool.False) {
            acc
        } else {
            s = Rng.step(acc.state)
            ## Copy the digit of another unshaded cell in the same row or
            ## column, so this cell repeats a digit and has to go.
            r = i / n
            c = i % n
            line = if s % 2 == 0 { List.map(RocList.range(0, n), |k| r * n + k) } else { List.map(RocList.range(0, n), |k| k * n + c) }
            donors = List.keep_if(line, |j| j != i and !(List.get(answer, j) ?? Bool.False))
            count = List.len(donors)
            donor = if count == 0 { i } else { List.get(donors, (s / 2) % count) ?? i }
            { digits: RocList.replace_at(acc.digits, i, List.get(latin, donor) ?? 1), state: s }
        }
    }).digits
    {
        difficulty: "normal",
        seed,
        size: n,
        digits,
        answer,
        marks: List.repeat(plain, n * n),
        selected: n * n,
        history: [],
        won: Bool.False,
        hints: 0,
        hints_used: 0,
        spent: 0,
        attempts: 0,
        notice: "",
    }
}

## ---- rules -----------------------------------------------------------------------

neighbours : U64, U64 -> List(U64)
neighbours = |n, i| {
    r = i / n
    c = i % n
    up = if r > 0 { [i - n] } else { [] }
    down = if r + 1 < n { [i + n] } else { [] }
    left = if c > 0 { [i - 1] } else { [] }
    right = if c + 1 < n { [i + 1] } else { [] }
    List.concat(List.concat(up, down), List.concat(left, right))
}

## True when the cells not shaded form one side-by-side connected region.
connected : U64, List(Bool) -> Bool
connected = |n, dark| {
    whites = List.keep_if(RocList.range(0, n * n), |i| !(List.get(dark, i) ?? Bool.False))
    match List.first(whites) {
        Ok(start) => {
            reached = List.fold(RocList.range(0, n * n), set_bool(List.repeat(Bool.False, n * n), start, Bool.True), |seen, _step| {
                List.map_with_index(seen, |was, i| {
                    was or (!(List.get(dark, i) ?? Bool.False) and List.any(neighbours(n, i), |j| List.get(seen, j) ?? Bool.False))
                })
            })
            List.all(whites, |i| List.get(reached, i) ?? Bool.False)
        }
        Err(_) => Bool.False
    }
}

dark_of : Model -> List(Bool)
dark_of = |model| List.map(model.marks, |m| m == shaded)

## Unshaded cells whose digit repeats among the unshaded cells of a line.
duplicates : Model -> List(U64)
duplicates = |model| {
    n = model.size
    dark = dark_of(model)
    List.keep_if(RocList.range(0, n * n), |i| {
        d = List.get(model.digits, i) ?? 0
        !(List.get(dark, i) ?? Bool.False) and List.any(RocList.range(0, n * n), |j| j != i and !(List.get(dark, j) ?? Bool.False) and (List.get(model.digits, j) ?? 0) == d and (j / n == i / n or j % n == i % n))
    })
}

## Shaded cells that touch another shaded cell.
touching : Model -> List(U64)
touching = |model| {
    dark = dark_of(model)
    List.keep_if(RocList.range(0, model.size * model.size), |i| (List.get(dark, i) ?? Bool.False) and List.any(neighbours(model.size, i), |j| List.get(dark, j) ?? Bool.False))
}

solved : Model -> Bool
solved = |model| List.is_empty(duplicates(model)) and List.is_empty(touching(model)) and connected(model.size, dark_of(model))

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
        Ok(d) => { ..m, difficulty: d, notice: "Difficulty: ${d}" }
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
    if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else if command == "" {
        refuse(model, "empty command; type help")
    } else if command == "help" or command == "?" {
        if List.len(args) == 1 {
            { ..model, notice: "NOTICE: shade cells so no digit repeats among unshaded cells in any row or column, no shaded cells touch, and unshaded cells stay connected. Commands: shade|circle|clear|select <row> <col>, s/o/. on the selected cell, ^ < v > to move the selection, undo, hint (3 per attempt), reset, next, new <seed> [5|6|7|8]." }
        } else {
            refuse(model, "help takes no arguments")
        }
    } else if List.contains(["reset", "restart", "retry"], command) {
        if List.len(args) == 1 { reset_game(model) } else { refuse(model, "reset takes no arguments") }
    } else if command == "new" or command == "deal" {
        if List.len(args) == 2 or List.len(args) == 3 {
            new_game(model, List.get(args, 1) ?? "", List.get(args, 2) ?? "")
        } else {
            refuse(model, "usage: new <seed> [5|6|7|8]")
        }
    } else if command == "undo" or command == "u" {
        if List.len(args) == 1 { undo(model) } else { refuse(model, "undo takes no arguments") }
    } else if command == "hint" {
        if List.len(args) == 1 { hint(model) } else { refuse(model, "hint takes no arguments") }
    } else if command == "next" or command == "continue" {
        if List.len(args) == 1 { next_game(model) } else { refuse(model, "next takes no arguments") }
    } else if List.contains(["^", "v", "<", ">", "up", "down", "left", "right", "h", "j", "k", "l"], command) and List.len(args) == 1 {
        navigate(model, command)
    } else if List.len(args) == 1 {
        shorthand(model, command)
    } else {
        apply_move(model, normalize(args))
    }
}

## Feedback helpers: a refusal changes only the notice.
refuse : Model, Str -> Model
refuse = |model, why| { ..model, notice: "ERROR: ${why}" }

## Move budget by board size; spending it without solving loses.
budget : Model -> U64
budget = |model| model.size * model.size * 8 / 5

is_lost : Model -> Bool
is_lost = |model| !(model.won) and model.spent >= budget(model)

moves_left : Model -> U64
moves_left = |model| if model.spent >= budget(model) { 0 } else { budget(model) - model.spent }

## S-F grade for a finished board; "-" while playing.
grade : Model -> Str
grade = |model|
    if is_lost(model) {
        "F"
    } else if !(model.won) {
        "-"
    } else {
        effort = model.spent + model.hints * 5 + model.attempts * 10
        if effort <= model.size * 2 {
            "S"
        } else if effort <= model.size * 3 {
            "A"
        } else if effort <= model.size * 4 {
            "B"
        } else if effort <= model.size * 6 {
            "C"
        } else {
            "D"
        }
    }

## Reset repeats the same seed and size, but the attempt and the
## cumulative hints stay on the score, so it cannot farm a clean run.
reset_game : Model -> Model
reset_game = |model|
    if model.spent == 0 and List.is_empty(model.history) {
        refuse(model, "nothing to reset yet; make a move first")
    } else {
        fresh = deal(model.seed, model.size)
        { ..fresh, attempts: model.attempts + 1, hints: model.hints, notice: "NOTICE: reset to the same seed and size; attempt ${(model.attempts + 2).to_str()}, cumulative hints kept for score." }
    }

## Next is earned: a win escalates to the next size up (capped at 8)
## on the next seed; a loss retries the same size on the next seed.
next_game : Model -> Model
next_game = |model|
    if model.won {
        n = if model.size < 8 { model.size + 1 } else { 8 }
        { ..deal(model.seed + 1, n), notice: "NOTICE: next board, ${n.to_str()}x${n.to_str()} seed=${(model.seed + 1).to_str()}." }
    } else if is_lost(model) {
        { ..deal(model.seed + 1, model.size), notice: "NOTICE: retry at ${model.size.to_str()}x${model.size.to_str()} on seed=${(model.seed + 1).to_str()}." }
    } else {
        refuse(model, "next unlocks after a win (size up) or a loss (new seed); finish, reset, or deal new")
    }

## Canonicalise a typed move: case, extra spaces, verb aliases and the
## "shade 1,1" coordinate form all become "shade 1 1" in the history.
normalize : List(Str) -> Str
normalize = |args| {
    lowered = List.map(args, RocText.lowercase)
    verb0 = List.get(lowered, 0) ?? ""
    verb =
        if List.contains(["black", "darken"], verb0) {
            "shade"
        } else if List.contains(["white", "keep"], verb0) {
            "circle"
        } else if verb0 == "erase" {
            "clear"
        } else if List.contains(["sel", "goto"], verb0) {
            "select"
        } else {
            verb0
        }
    if List.len(lowered) == 3 {
        "${verb} ${List.get(lowered, 1) ?? ""} ${List.get(lowered, 2) ?? ""}"
    } else if List.len(lowered) == 2 {
        pair = Str.split_on(List.get(lowered, 1) ?? "", ",")
        if List.len(pair) == 2 {
            "${verb} ${List.get(pair, 0) ?? ""} ${List.get(pair, 1) ?? ""}"
        } else {
            Str.join_with(lowered, " ")
        }
    } else {
        Str.join_with(lowered, " ")
    }
}

new_game : Model, Str, Str -> Model
new_game = |model, seed_text, size_text| match U64.from_str(seed_text) {
    Ok(seed) =>
        if size_text == "" {
            { ..init(seed), notice: "NOTICE: new board, seed=${seed.to_str()}." }
        } else {
            match U64.from_str(size_text) {
                Ok(n) => if List.contains(sizes, n) { { ..deal(seed, n), notice: "NOTICE: new ${n.to_str()}x${n.to_str()} board, seed=${seed.to_str()}." } } else { refuse(model, "size must be 5, 6, 7 or 8") }
                Err(_) => refuse(model, "size must be 5, 6, 7 or 8")
            }
        }
    Err(_) => refuse(model, "seed must be a whole number; usage: new <seed> [5|6|7|8]")
}

## One-letter moves on the selected cell: s or # shades, o circles and
## . or 0 clears.
shorthand : Model, Str -> Model
shorthand = |model, word| {
    n = model.size
    known = List.contains(["s", "#", "shade", "black", "darken", "o", "circle", "white", "keep", ".", "0", "clear", "erase"], word)
    if !(known) {
        refuse(model, "unknown command \"${word}\"; type help")
    } else if model.selected >= n * n {
        refuse(model, "no cell selected; use > or v, or select <row> <col> first")
    } else {
        spot = "${(model.selected / n + 1).to_str()} ${(model.selected % n + 1).to_str()}"
        if List.contains(["s", "#", "shade", "black", "darken"], word) {
            apply_move(model, "shade ${spot}")
        } else if List.contains(["o", "circle", "white", "keep"], word) {
            apply_move(model, "circle ${spot}")
        } else {
            apply_move(model, "clear ${spot}")
        }
    }
}

## Apply one canonical move and record it, spending one move of the
## budget, or refuse with an ERROR notice and no other change.
apply_move : Model, Str -> Model
apply_move = |model, move|
    if model.won {
        refuse(model, "board solved and locked; use next or reset")
    } else if is_lost(model) {
        refuse(model, "out of moves, board lost and locked; use reset or next")
    } else {
        match next_state(model, move) {
            Ok(next) => {
                done = solved(next)
                spent = model.spent + 1
                tail =
                    if done {
                        " SOLVED."
                    } else if spent >= budget(model) {
                        " That was the last move; board lost."
                    } else {
                        ""
                    }
                { ..next, history: List.append(model.history, move), spent, won: done, notice: "NOTICE: ${move}.${tail}" }
            }
            Err(why) => refuse(model, why)
        }
    }

## Undo replays history minus its last move. The spent-move count,
## hints and attempts are not refunded, so undo cannot farm score or
## dodge the move budget.
undo : Model -> Model
undo = |model|
    if model.won {
        refuse(model, "board solved and locked; undo cannot reopen it, use next or reset")
    } else if is_lost(model) {
        refuse(model, "out of moves, board lost and locked; undo cannot reopen it, use reset or next")
    } else if List.is_empty(model.history) {
        refuse(model, "nothing to undo")
    } else {
        replayed = play(deal(model.seed, model.size), List.drop_last(model.history, 1))
        { ..replayed, hints: model.hints, hints_used: model.hints_used, attempts: model.attempts, spent: model.spent, selected: model.selected, notice: "NOTICE: undid the last move; spent moves and hints are not refunded." }
    }

## Hint selects a repeat cell the deal shades (or a touching shade to
## clear). It is capped at 3 per attempt and its score cost escalates,
## so it cannot oracle-solve the board.
hint : Model -> Model
hint = |model| {
    n = model.size
    hint_cells = List.keep_if(duplicates(model), |i| List.get(model.answer, i) == Ok(Bool.True) and List.get(model.marks, i) != Ok(shaded))
    pool = if List.is_empty(hint_cells) { touching(model) } else { hint_cells }
    fresh = List.keep_if(pool, |i| i != model.selected)
    pick = List.first(if List.is_empty(fresh) { pool } else { fresh })
    if model.won {
        refuse(model, "board solved and locked; use next or reset")
    } else if is_lost(model) {
        refuse(model, "out of moves, board lost and locked; use reset or next")
    } else if model.hints_used >= 3 {
        refuse(model, "hint limit reached (3 per attempt); reset or deal new for more")
    } else {
        match pick {
            Ok(i) => {
                moved = apply_move(model, "select ${(i / n + 1).to_str()} ${(i % n + 1).to_str()}")
                base = if List.len(moved.history) == List.len(model.history) { { ..model, spent: model.spent + 1 } } else { moved }
                advice = if List.is_empty(hint_cells) { "that shade touches another; clear one of them" } else { "consider shading the selected cell" }
                { ..base, hints: model.hints + 1, hints_used: model.hints_used + 1, selected: i, notice: "NOTICE: hint ${(model.hints_used + 1).to_str()}/3, row ${(i / n + 1).to_str()} col ${(i % n + 1).to_str()} selected; ${advice}. Hint cost applied." }
            }
            Err(_) => refuse(model, "no hint available: no repeats or touching shades to point at")
        }
    }
}

hint_available : Model -> Bool
hint_available = |model| {
    hint_cells = List.keep_if(duplicates(model), |i| List.get(model.answer, i) == Ok(Bool.True) and List.get(model.marks, i) != Ok(shaded))
    !(List.is_empty(hint_cells)) or !(List.is_empty(touching(model)))
}

## Button/keyboard navigation moves the selection without counting a
## move; snapshot carries the selection explicitly.
navigate : Model, Str -> Model
navigate = |model, command| {
    n = model.size
    start = if model.selected >= n * n { 0 } else { model.selected }
    r = start / n
    c = start % n
    nr = if command == "^" or command == "up" or command == "k" { (r + n - 1) % n } else if command == "v" or command == "down" or command == "j" { (r + 1) % n } else { r }
    nc = if command == "<" or command == "left" or command == "h" { (c + n - 1) % n } else if command == ">" or command == "right" or command == "l" { (c + 1) % n } else { c }
    if model.won or is_lost(model) {
        refuse(model, "board finished and locked; use next or reset")
    } else {
        { ..model, selected: nr * n + nc, notice: "NOTICE: selected row ${(nr + 1).to_str()} col ${(nc + 1).to_str()}." }
    }
}

## Live score: progress against repeats, penalties for touching
## shades, spent moves (never refunded), escalating hints and reset
## attempts, plus a solve bonus.
score : Model -> U64
score = |model| {
    base = model.size * model.size * 20
    penalty = List.len(duplicates(model)) * 15 + List.len(touching(model)) * 40 + model.spent * 5 + model.hints * 30 + model.hints * model.hints * 10 + model.attempts * 75
    bonus = if model.won { 500 } else { 0 }
    if base + bonus > penalty { base + bonus - penalty } else { 0 }
}

next_state : Model, Str -> Try(Model, Str)
next_state = |model, move| {
    n = model.size
    args = Str.split_on(move, " ")
    command = List.get(args, 0) ?? ""
    r = coord(n, List.get(args, 1) ?? "")
    c = coord(n, List.get(args, 2) ?? "")
    i = r * n + c
    current = List.get(model.marks, i) ?? plain
    target =
        if command == "shade" {
            shaded
        } else if command == "circle" {
            circled
        } else if command == "clear" {
            plain
        } else {
            99
        }
    if !(List.contains(["shade", "circle", "clear", "select"], command)) or List.len(args) != 3 {
        Err("usage: shade|circle|clear|select <row> <col> with row and col from 1 to ${n.to_str()}")
    } else if r >= n or c >= n {
        Err("row and col must be from 1 to ${n.to_str()}")
    } else if command == "select" {
        if i == model.selected { Err("that cell is already selected") } else { Ok({ ..model, selected: i }) }
    } else if target == current {
        Err(if target == shaded { "that cell is already shaded" } else if target == circled { "that cell is already circled" } else { "that cell is already clear" })
    } else {
        Ok({ ..model, marks: RocList.replace_at(model.marks, i, target) })
    }
}

## A 1-based row or column number as a 0-based index, or n when invalid.
coord : U64, Str -> U64
coord = |n, text| match U64.from_str(text) {
    Ok(v) => if v >= 1 and v <= n { v - 1 } else { n }
    Err(_) => n
}

## A primary click shades a cell, or clears it when it is already shaded;
## a secondary click circles it, or clears the circle. Either click also
## selects the cell for the one-letter moves. x is the column, y the row,
## both 0-based.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        tap = Pointer.read(event)
        button = tap.button
        n = model.size
        if !(tap.release and tap.is_click) {
            model
        } else if button != "primary" and button != "secondary" {
            refuse(model, "only primary (shade) and secondary (circle) clicks count")
        } else if tap.x >= n or tap.y >= n {
            refuse(model, "click outside the ${n.to_str()}x${n.to_str()} board")
        } else {
            i = tap.y * n + tap.x
            spot = "${(tap.y + 1).to_str()} ${(tap.x + 1).to_str()}"
            current = List.get(model.marks, i) ?? plain
            move =
                if button == "primary" {
                    if current == shaded { "clear ${spot}" } else { "shade ${spot}" }
                } else if current == circled {
                    "clear ${spot}"
                } else {
                    "circle ${spot}"
                }
            moved = apply_move(model, move)
            if List.len(moved.history) == List.len(model.history) { moved } else { { ..moved, selected: i } }
        }
    }
    Err(_) => refuse(model, "malformed pointer input")
}

## ---- views -----------------------------------------------------------------------

mark_char : U64 -> Str
mark_char = |m| if m == shaded { "#" } else if m == circled { "o" } else { "." }

mark_rows : Model -> List(Str)
mark_rows = |model| List.map(RocList.range(0, model.size), |r| Str.join_with(List.map(List.sublist(model.marks, { start: r * model.size, len: model.size }), mark_char), ""))

digit_rows : Model -> List(Str)
digit_rows = |model| List.map(RocList.range(0, model.size), |r| Str.join_with(List.map(List.sublist(model.digits, { start: r * model.size, len: model.size }), |d| d.to_str()), ""))

view : Model -> Str
view = |model| {
    n = model.size
    dups = duplicates(model)
    near = touching(model)
    cell_text = |i| {
        m = List.get(model.marks, i) ?? plain
        d = (List.get(model.digits, i) ?? 0).to_str()
        body =
            if m == shaded {
                "##"
            } else if m == circled {
                "(${d}"
            } else {
                " ${d}"
            }
        flag =
            if i == model.selected {
                "<"
            } else if List.contains(dups, i) or List.contains(near, i) {
                "!"
            } else if m == circled {
                ")"
            } else {
                " "
            }
        "${body}${flag}"
    }
    lines = List.map(RocList.range(0, n), |r| "${RocText.pad_left((r + 1).to_str(), 2)} ${Str.join_with(List.map(RocList.range(0, n), |c| cell_text(r * n + c)), "")}")
    header = "   ${Str.join_with(List.map(RocList.range(1, n + 1), |c| RocText.pad_left(c.to_str(), 2)), " ")}"
    status =
        if model.won {
            "SOLVED in ${model.spent.to_str()} spent moves - grade ${grade(model)} - hints ${model.hints.to_str()}"
        } else if is_lost(model) {
            "LOST - out of moves (${budget(model).to_str()} spent) - grade F - repeats ${List.len(dups).to_str()}"
        } else {
            linked = if connected(n, dark_of(model)) { "connected" } else { "split" }
            "Repeats ${List.len(dups).to_str()} - touching ${List.len(near).to_str()} - white cells ${linked} - moves left ${moves_left(model).to_str()}/${budget(model).to_str()} - hints ${model.hints_used.to_str()}/3"
        }
    goal = "GOAL: shade cells so no digit repeats among unshaded cells in any row or column, no shaded cells touch side by side, and the unshaded cells stay connected."
    danger =
        if model.won {
            "DANGER: none - solved and locked; next escalates a size, reset replays this board at a score cost."
        } else if is_lost(model) {
            "DANGER: the move budget is spent, so this board is lost and locked; next retries a new seed, reset replays this board at a score cost."
        } else {
            "DANGER: ${moves_left(model).to_str()} moves left - spent moves, hints and resets are never refunded, and touching shades or a split white region block the win."
        }
    notice_line = if model.notice == "" { "NOTICE: type help, or use a button below exactly as written." } else { model.notice }
    title = "HITORI ${n.to_str()}x${n.to_str()} seed=${model.seed.to_str()} score=${score(model).to_str()} grade=${grade(model)} attempt=${(model.attempts + 1).to_str()}"
    Str.join_with(List.concat(List.concat([title, goal, danger, header], lines), [status, notice_line, buttons_line(model)]), "\n")
}

## State-aware buttons: every label is an exact typed command that
## does something right now (dead actions are omitted, never shown).
buttons_line : Model -> Str
buttons_line = |model| {
    n = model.size
    if model.won or is_lost(model) {
        "Buttons: next | reset | new ${(model.seed + 1).to_str()} ${n.to_str()} | help"
    } else {
        cell =
            if model.selected >= n * n {
                ["select 1 1"]
            } else {
                current = List.get(model.marks, model.selected) ?? plain
                if current == shaded {
                    ["o", "."]
                } else if current == circled {
                    ["s", "."]
                } else {
                    ["s", "o"]
                }
            }
        extras = List.concat(
            List.concat(
                if List.is_empty(model.history) { [] } else { ["undo"] },
                if model.hints_used < 3 and hint_available(model) { ["hint"] } else { [] },
            ),
            List.concat(if model.spent > 0 { ["reset"] } else { [] }, ["help"]),
        )
        "Buttons: ${Str.join_with(List.concat(List.concat(["^", "<", "v", ">"], cell), extras), " | ")}"
    }
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## The public projection: the digits, the player's marks and which cells
## break a rule. The generator's shading is never included.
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
        { key: "app_id", value: RocJson.String("hitori") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "size", value: RocJson.Number(model.size.to_str()) },
        { key: "digits", value: RocJson.from_strings(digit_rows(model)) },
        { key: "marks", value: RocJson.from_strings(mark_rows(model)) },
        { key: "selected", value: RocJson.Number(model.selected.to_str()) },
        { key: "duplicates", value: json_numbers(duplicates(model)) },
        { key: "touching", value: json_numbers(touching(model)) },
        { key: "connected", value: RocJson.Bool(connected(model.size, dark_of(model))) },
        { key: "moves", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "spent", value: RocJson.Number(model.spent.to_str()) },
        { key: "budget", value: RocJson.Number(budget(model).to_str()) },
        { key: "moves_left", value: RocJson.Number(moves_left(model).to_str()) },
        { key: "attempts", value: RocJson.Number(model.attempts.to_str()) },
        { key: "hints_used", value: RocJson.Number(model.hints_used.to_str()) },
        { key: "grade", value: RocJson.String(grade(model)) },
        { key: "lost", value: RocJson.Bool(is_lost(model)) },
        { key: "notice", value: RocJson.String(model.notice) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("hitori") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "outcome", value: RocJson.String(if model.won { "won" } else if is_lost(model) { "lost" } else { "in_progress" }) },
                { key: "score", value: RocJson.Number(score(model).to_str()) },
                { key: "summary", value: RocJson.String("${model.size.to_str()}x${model.size.to_str()} grade ${grade(model)} in ${model.spent.to_str()} spent moves, ${model.hints.to_str()} hints, attempt ${(model.attempts + 1).to_str()}") },
            ]),
        },
    ]),
    "{}",
)

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: seed and size fix the deal and the history
## replays the moves. Marks and won are kept as checks. The spent,
## attempts, hints_used and notice fields are additive: legacy version-1
## snapshots without them still restore (spent defaults to the history
## length, attempts to 0), so old saves are preserved, not rejected.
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
id_raw_snapshot = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "size", value: RocJson.Number(model.size.to_str()) },
        { key: "history", value: RocJson.from_strings(model.history) },
        { key: "marks", value: RocJson.from_strings(mark_rows(model)) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "hints_used", value: RocJson.Number(model.hints_used.to_str()) },
        { key: "spent", value: RocJson.Number(model.spent.to_str()) },
        { key: "attempts", value: RocJson.Number(model.attempts.to_str()) },
        { key: "notice", value: RocJson.String(model.notice) },
        { key: "selected", value: RocJson.Number(model.selected.to_str()) },
    ]),
    "{}",
)

## Re-deal and replay; any move that does not apply, or a check field that
## disagrees with the replay, restores a fresh seed-zero game.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        n = RocJson.get_number_u64_or(doc, "size", 0)
        well_formed = RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed") and List.contains(sizes, n)
        if !well_formed {
            init(0)
        } else {
            base = deal(RocJson.get_number_u64_or(doc, "seed", 0), n)
            history = RocJson.get_strings_or(doc, "history", [])
            ## Replay through next_state directly so a legacy history
            ## longer than today's budget still restores (as a loss);
            ## moves after a win are unreachable and reject the save.
            replayed = List.fold(history, { model: base, ok: Bool.True }, |acc, move| {
                if !(acc.ok) or acc.model.won {
                    { model: acc.model, ok: Bool.False }
                } else {
                    match next_state(acc.model, move) {
                        Ok(next) => { model: { ..next, history: List.append(acc.model.history, move), spent: acc.model.spent + 1, won: solved(next) }, ok: Bool.True }
                        Err(_) => { model: acc.model, ok: Bool.False }
                    }
                }
            })
            replayed_model = replayed.model
            modern = RocJson.has_number_u64(doc, "spent")
            spent = RocJson.get_number_u64_or(doc, "spent", List.len(history))
            hints = RocJson.get_number_u64_or(doc, "hints", 0)
            hints_used = RocJson.get_number_u64_or(doc, "hints_used", if hints <= 3 { hints } else { 3 })
            attempts = RocJson.get_number_u64_or(doc, "attempts", 0)
            notice = RocJson.get_string_or(doc, "notice", "")
            selected = RocJson.get_number_u64_or(doc, "selected", replayed_model.selected)
            m = { ..replayed_model, hints, hints_used, spent, attempts, notice, selected }
            ## Reachable-state validation: counters must be ones real
            ## play could produce, so a forged snapshot cannot refund
            ## spent moves, hints or attempts to inflate the score.
            counters_ok =
                spent >= List.len(history)
                and hints_used <= 3
                and attempts <= 10000
                and (notice == "" or Str.contains(notice, "NOTICE:") or Str.contains(notice, "ERROR:"))
                and selected <= n * n
                and (!(modern) or (spent <= budget(base) and hints >= hints_used and hints <= 3 * (attempts + 1)))
            consistent = replayed.ok and counters_ok and RocJson.get_strings_or(doc, "marks", []) == mark_rows(m) and RocJson.get_bool_or(doc, "won", Bool.False) == m.won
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
json_numbers : List(U64) -> RocJson
json_numbers = |items| RocJson.Array(List.map(items, |v| RocJson.Number(v.to_str())))

## ---- deterministic test oracle -------------------------------------------------

## One `shade` per cell of the generator's shading, in reading order.
solving_moves : Model -> List(Str)
solving_moves = |model| {
    n = model.size
    cells = List.keep_if(RocList.range(0, n * n), |i| List.get(model.answer, i) ?? Bool.False)
    List.map(cells, |i| "shade ${(i / n + 1).to_str()} ${(i % n + 1).to_str()}")
}

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

## Core-state equality ignoring the feedback notice: a refusal must
## change nothing else, and must say ERROR.
same_core : Model, Model -> Bool
same_core = |a, b| { ..a, notice: "" } == { ..b, notice: "" }

refused : Model, Str -> Bool
refused = |model, command| {
    after = update(model, 0, command)
    same_core(after, model) and Str.contains(after.notice, "ERROR:")
}

## Deals are deterministic and every size is reachable from the seed.
expect deal(11, 6) == deal(11, 6)
expect init(0).size == 5 and init(1).size == 6 and init(2).size == 7 and init(3).size == 8
expect deal(1, 7).digits != deal(2, 7).digits

## The generator's shading keeps shaded cells apart and the rest connected,
## shades something, and leaves every line free of repeats.
expect List.all(RocList.range(0, 12), |s| {
    g = init(s)
    answered = { ..g, marks: List.map(g.answer, |b| if b { shaded } else { plain }) }
    List.any(g.answer, |b| b) and solved(answered) and List.all(g.digits, |d| d >= 1 and d <= g.size)
})

## The fresh deal has repeats to resolve and is not already solved.
expect List.all(RocList.range(0, 8), |s| !(List.is_empty(duplicates(init(s)))) and !(init(s).won))

## Illegal moves change nothing but the ERROR notice.
expect {
    g = deal(4, 5)
    List.all(
        ["shade 0 1", "shade 6 1", "shade 1 x", "clear 1 1", "circle 1", "fill 1 1", "s", "o", "dance", "new x", "new 1 4", "reset", "undo", "next", "", Pointer.click("middle", 0, 0), Pointer.click("primary", 5, 0)],
        |bad| refused(g, bad),
    ) and update(g, 0, "{\"type\":\"pointer\"}") == g
}
expect {
    g = update(deal(4, 5), 0, "shade 1 1")
    refused(g, "shade 1 1") and List.len(g.history) == 1 and g.spent == 1
}

## Shorthand on the selection and pointer clicks.
expect {
    g = deal(4, 5)
    a = update(g, 0, "select 2 3")
    b = update(a, 0, "S")
    c = update(b, 0, "o")
    d = update(c, 0, ".")
    a.selected == 7 and (List.get(b.marks, 7) ?? 0) == shaded and (List.get(c.marks, 7) ?? 0) == circled and (List.get(d.marks, 7) ?? 9) == plain and d.history == ["select 2 3", "shade 2 3", "circle 2 3", "clear 2 3"] and refused(a, "select 2 3")
}
expect {
    g = deal(4, 5)
    a = update(g, 0, Pointer.click("primary", 2, 1))
    b = update(a, 0, Pointer.click("primary", 2, 1))
    c = update(b, 0, Pointer.click("secondary", 2, 1))
    d = update(c, 0, Pointer.click("secondary", 2, 1))
    (List.get(a.marks, 7) ?? 0) == shaded and (List.get(b.marks, 7) ?? 9) == plain and (List.get(c.marks, 7) ?? 0) == circled and (List.get(d.marks, 7) ?? 9) == plain
}

## Rule highlights: two touching shaded cells, and a shading that walls off
## a corner, are reported.
expect {
    g = play(deal(4, 5), ["shade 1 1", "shade 1 2"])
    touching(g) == [0, 1] and Str.contains(view(g), "!")
}
expect {
    g = play(deal(4, 5), ["shade 1 2", "shade 2 1"])
    !(connected(5, dark_of(g))) and Str.contains(view(g), "split")
}

## Win detection at every size, with no moves after the win.
expect List.all(sizes, |n| {
    g = deal(9, n)
    moves = solving_moves(g)
    done = play(g, moves)
    done.won and !(play(g, List.drop_last(moves, 1)).won) and refused(done, "clear 1 1") and refused(done, "undo") and Str.contains(view(done), "SOLVED") and grade(done) != "-" and grade(done) != "F" and Str.contains(view(done), "Buttons: next")
})

## Snapshot and restore round-trip at every step, and a restored game
## finishes the same way.
expect {
    g = deal(13, 7)
    moves = List.concat(["select 1 1", "circle 1 1", "shade 1 1", "clear 1 1"], solving_moves(g))
    steps = List.fold(moves, [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    List.all(steps, |s| restore(snapshot(s)) == s) and (List.last(steps) ?? g).won
}
expect {
    g = deal(21, 8)
    moves = solving_moves(g)
    half = play(g, List.take_first(moves, 3))
    rest = List.drop_first(moves, 3)
    play(restore(snapshot(half)), rest) == play(half, rest) and play(half, rest).won
}
expect restore("not json") == init(0)
expect {
    g = update(deal(2, 5), 0, "shade 1 1")
    restore(snapshot({ ..g, won: Bool.True })) == init(0) and restore(snapshot({ ..g, marks: List.repeat(plain, 25) })) == init(0)
}
expect {
    reset = update(update(deal(2, 5), 0, "shade 1 1"), 0, "reset")
    reset.seed == 2 and reset.size == 5 and List.is_empty(reset.history) and reset.spent == 0 and reset.attempts == 1 and score(reset) < score(deal(2, 5))
}
expect same_core(update(deal(2, 5), 0, "new 7 8"), deal(7, 8)) and same_core(update(deal(2, 5), 0, "new 7"), init(7))

## Hidden information: the generator's shading never shows in the records
## or the view before the player has shaded those cells.
expect {
    g = deal(8, 6)
    steps = List.fold(List.drop_last(solving_moves(g), 1), [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    fresh = Str.join_with(List.repeat(".", 6), "")
    List.all(steps, |s| !(Str.contains(records(s), "answer")) and !(Str.contains(records(s), "SOLVED")) and !(s.won)) and List.all(mark_rows(g), |row| row == fresh) and !(Str.contains(view(g), "#"))
}
expect Str.contains(records(play(deal(8, 6), solving_moves(deal(8, 6)))), "\"outcome\":\"won\"")
expect Str.contains(view(deal(0, 5)), "HITORI 5x5 seed=0")
expect {
    g = deal(4, 5)
    moved = play(g, ["shade 1 1", "circle 2 2"])
    undone = update(moved, 0, "undo")
    List.len(undone.history) == 1 and refused(g, "undo") and undone.spent == moved.spent
    and restore(snapshot(undone)) == undone
}
expect {
    g = deal(4, 5)
    hinted = update(g, 0, "hint")
    hinted.hints == 1 and hinted.selected < 25 and score(hinted) < score(g) + 100
    and restore(snapshot(hinted)) == hinted and Str.contains(view(hinted), "Buttons:") and Str.contains(hinted.notice, "hint 1/3")
}
expect {
    g = update(deal(4, 5), 0, ">")
    g.selected == 1 and update(g, 0, "right").selected == 2 and update(g, 0, "^").selected == 21
    and restore(snapshot(update(g, 0, "right"))) == update(g, 0, "right")
    and update(play(deal(9, 5), solving_moves(deal(9, 5))), 0, "next").size == 6
}

## GOAL, DANGER and a verbatim state-aware Buttons row: labels are
## exact typed commands, and dead actions are omitted.
expect {
    g = deal(4, 5)
    v = view(g)
    Str.contains(v, "GOAL:") and Str.contains(v, "DANGER:") and Str.contains(v, "Buttons: ^ | < | v | > | select 1 1")
    and !(Str.contains(v, "[Hint]")) and !(Str.contains(v, "undo")) and !(Str.contains(v, "next"))
    and Str.contains(view(update(g, 0, "select 1 1")), "| s | o |")
    and Str.contains(view(play(g, ["select 1 1", "s"])), "| o | . |")
}
expect {
    g = deal(4, 5)
    helped = update(g, 0, "help")
    same_core(helped, g) and Str.contains(helped.notice, "NOTICE:")
}

## Canonicalisation and aliases land in the history in canonical form.
expect {
    g = play(deal(4, 5), ["  SHADE   1,1 ", "black 1 2", "keep 2 1", "erase 1 1", "sel 3 3"])
    g.history == ["shade 1 1", "shade 1 2", "circle 2 1", "clear 1 1", "select 3 3"]
}

## Hints are capped at 3 per attempt, and reset keeps the cumulative
## hints and attempts, so hint-then-reset cannot farm a clean score.
expect {
    g = deal(4, 5)
    hinted = play(g, ["hint", "hint", "hint"])
    reset = update(hinted, 0, "reset")
    hinted.hints_used == 3 and refused(hinted, "hint")
    and reset.hints == 3 and reset.hints_used == 0 and reset.attempts == 1 and score(reset) < score(g)
    and restore(snapshot(reset)) == reset
}

## Undo does not refund spent moves: shade, undo, shade costs 2.
expect {
    g = play(deal(4, 5), ["shade 1 1", "undo", "shade 1 1"])
    g.spent == 2 and List.len(g.history) == 1
}

## Button-only win: select each answer cell and press s, exactly the
## labels the Buttons row offers, then next escalates the size.
expect {
    g = deal(9, 5)
    cells = List.keep_if(RocList.range(0, 25), |i| List.get(g.answer, i) ?? Bool.False)
    moves = List.fold(cells, [], |acc, i| List.concat(acc, ["select ${(i / 5 + 1).to_str()} ${(i % 5 + 1).to_str()}", "s"]))
    done = play(g, moves)
    done.won and grade(done) != "F" and Str.contains(records(done), "\"grade\"")
    and update(done, 0, "next").size == 6 and restore(snapshot(done)) == done
}

## Button-only loss: toggling one cell with s/. spends the whole
## budget, locks the board at grade F, and next retries a new seed.
expect {
    g = deal(4, 5)
    toggles = List.map(RocList.range(0, 60), |k| if k % 2 == 0 { "s" } else { "." })
    lost = play(g, List.concat(["select 1 1"], toggles))
    is_lost(lost) and !(lost.won) and grade(lost) == "F" and lost.spent == budget(g)
    and Str.contains(view(lost), "LOST") and Str.contains(records(lost), "\"outcome\":\"lost\"")
    and refused(lost, "s") and refused(lost, "undo") and refused(lost, "hint")
    and update(lost, 0, "next").seed == 5 and update(lost, 0, "next").size == 5
    and update(lost, 0, "reset").attempts == 1 and restore(snapshot(lost)) == lost
}

## Legacy version-1 snapshots (no spent/attempts/hints_used/notice)
## still restore, with spent defaulting to the history length.
expect {
    legacy = "{\"version\":1,\"seed\":2,\"size\":5,\"history\":[\"shade 1 1\"],\"marks\":[\"#....\",\".....\",\".....\",\".....\",\".....\"],\"won\":false,\"hints\":0,\"selected\":25}"
    restored = restore(legacy)
    restored.history == ["shade 1 1"] and restored.spent == 1 and restored.attempts == 0
    and (List.get(restored.marks, 0) ?? 9) == shaded and Str.contains(snapshot(restored), "\"spent\":1")
}

## Forged counters are rejected: refunded spent, over-cap hints, a
## fake notice and an absurd attempt count are all unreachable.
expect {
    g = update(deal(2, 5), 0, "shade 1 1")
    restore(snapshot({ ..g, spent: 0 })) == init(0)
    and restore(snapshot({ ..g, spent: 999 })) == init(0)
    and restore(snapshot({ ..g, hints_used: 9 })) == init(0)
    and restore(snapshot({ ..g, notice: "hacked" })) == init(0)
    and restore(snapshot({ ..g, attempts: 99999 })) == init(0)
    and restore(snapshot({ ..g, selected: 999 })) == init(0)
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
