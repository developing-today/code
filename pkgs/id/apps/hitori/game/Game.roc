import lib.RocJson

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
## malformed, no change, or any move after the win) returns the state
## unchanged.

Model : {
    seed : U64,
    size : U64,
    digits : List(U64),
    answer : List(Bool),
    marks : List(U64),
    selected : U64,
    history : List(Str),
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
rng_next : U64 -> U64
rng_next = |state| {
    s = if state == 0 { 88172645463325252 } else { state }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

## Fisher-Yates shuffle driven by the generator.
shuffle : List(U64), U64 -> { items : List(U64), state : U64 }
shuffle = |items, state| {
    n = List.len(items)
    List.fold(range(0, n), { items, state }, |acc, k| {
        i = n - 1 - k
        if i == 0 {
            acc
        } else {
            s = rng_next(acc.state)
            j = s % (i + 1)
            { items: swap(acc.items, i, j), state: s }
        }
    })
}

swap : List(U64), U64, U64 -> List(U64)
swap = |list, i, j| {
    a = List.get(list, i) ?? 0
    b = List.get(list, j) ?? 0
    set_at(set_at(list, i, b), j, a)
}

## ---- deal ------------------------------------------------------------------------

## A fresh game: the seed also picks the size, so every size is reachable
## from the seed alone. `new <seed> <size>` picks it directly.
init : U64 -> Model
init = |seed| deal(seed, List.get(sizes, seed % List.len(sizes)) ?? 5)

deal : U64, U64 -> Model
deal = |seed, n| {
    state0 = rng_next(U64.bitwise_xor(seed, 11400714819323198485))
    rows = shuffle(range(0, n), state0)
    cols = shuffle(range(0, n), rows.state)
    labels = shuffle(range(1, n + 1), cols.state)
    latin = List.map(range(0, n * n), |i| {
        r = List.get(rows.items, i / n) ?? 0
        c = List.get(cols.items, i % n) ?? 0
        List.get(labels.items, (r + c) % n) ?? 1
    })
    order = shuffle(range(0, n * n), labels.state)
    answer = List.fold(order.items, List.repeat(Bool.False, n * n), |acc, i| {
        trial = set_bool(acc, i, Bool.True)
        if List.any(neighbours(n, i), |j| List.get(acc, j) ?? Bool.False) or !(connected(n, trial)) { acc } else { trial }
    })
    digits = List.fold(range(0, n * n), { digits: latin, state: order.state }, |acc, i| {
        if !(List.get(answer, i) ?? Bool.False) {
            acc
        } else {
            s = rng_next(acc.state)
            ## Copy the digit of another unshaded cell in the same row or
            ## column, so this cell repeats a digit and has to go.
            r = i / n
            c = i % n
            line = if s % 2 == 0 { List.map(range(0, n), |k| r * n + k) } else { List.map(range(0, n), |k| k * n + c) }
            donors = List.keep_if(line, |j| j != i and !(List.get(answer, j) ?? Bool.False))
            count = List.len(donors)
            donor = if count == 0 { i } else { List.get(donors, (s / 2) % count) ?? i }
            { digits: set_at(acc.digits, i, List.get(latin, donor) ?? 1), state: s }
        }
    }).digits
    {
        seed,
        size: n,
        digits,
        answer,
        marks: List.repeat(plain, n * n),
        selected: n * n,
        history: [],
        won: Bool.False,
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
    whites = List.keep_if(range(0, n * n), |i| !(List.get(dark, i) ?? Bool.False))
    match List.first(whites) {
        Ok(start) => {
            reached = List.fold(range(0, n * n), set_bool(List.repeat(Bool.False, n * n), start, Bool.True), |seen, _step| {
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
    List.keep_if(range(0, n * n), |i| {
        d = List.get(model.digits, i) ?? 0
        !(List.get(dark, i) ?? Bool.False) and List.any(range(0, n * n), |j| j != i and !(List.get(dark, j) ?? Bool.False) and (List.get(model.digits, j) ?? 0) == d and (j / n == i / n or j % n == i % n))
    })
}

## Shaded cells that touch another shaded cell.
touching : Model -> List(U64)
touching = |model| {
    dark = dark_of(model)
    List.keep_if(range(0, model.size * model.size), |i| (List.get(dark, i) ?? Bool.False) and List.any(neighbours(model.size, i), |j| List.get(dark, j) ?? Bool.False))
}

solved : Model -> Bool
solved = |model| List.is_empty(duplicates(model)) and List.is_empty(touching(model)) and connected(model.size, dark_of(model))

## ---- moves -----------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = lower(List.get(args, 0) ?? "")
    if command == "reset" and List.len(args) == 1 {
        if List.is_empty(model.history) { model } else { deal(model.seed, model.size) }
    } else if command == "new" and (List.len(args) == 2 or List.len(args) == 3) {
        new_game(model, List.get(args, 1) ?? "", List.get(args, 2) ?? "")
    } else if command == "" {
        model
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else if List.len(args) == 1 {
        shorthand(model, command)
    } else {
        apply_move(model, Str.join_with(List.map(args, lower), " "))
    }
}

new_game : Model, Str, Str -> Model
new_game = |model, seed_text, size_text| match U64.from_str(seed_text) {
    Ok(seed) =>
        if size_text == "" {
            init(seed)
        } else {
            match U64.from_str(size_text) {
                Ok(n) => if List.contains(sizes, n) { deal(seed, n) } else { model }
                Err(_) => model
            }
        }
    Err(_) => model
}

## One-letter moves on the selected cell: s or # shades, o circles and
## . or 0 clears.
shorthand : Model, Str -> Model
shorthand = |model, word| {
    n = model.size
    if model.selected >= n * n {
        model
    } else {
        spot = "${(model.selected / n + 1).to_str()} ${(model.selected % n + 1).to_str()}"
        if word == "s" or word == "#" {
            apply_move(model, "shade ${spot}")
        } else if word == "o" {
            apply_move(model, "circle ${spot}")
        } else if word == "." or word == "0" {
            apply_move(model, "clear ${spot}")
        } else {
            model
        }
    }
}

## Apply one canonical move and record it, or return the model unchanged.
apply_move : Model, Str -> Model
apply_move = |model, move| {
    if model.won {
        model
    } else {
        match next_state(model, move) {
            Ok(next) => { ..next, history: List.append(model.history, move), won: solved(next) }
            Err(_) => model
        }
    }
}

next_state : Model, Str -> Try(Model, [Illegal])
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
    if r >= n or c >= n or List.len(args) != 3 {
        Err(Illegal)
    } else if command == "select" {
        if i == model.selected { Err(Illegal) } else { Ok({ ..model, selected: i }) }
    } else if target == 99 or target == current {
        Err(Illegal)
    } else {
        Ok({ ..model, marks: set_at(model.marks, i, target) })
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
        button = string_field(event, "button")
        valid = string_field(event, "type") == "pointer" and string_field(event, "event") == "release" and bool_field(event, "is_click") and has_numeric_field(event, "x") and has_numeric_field(event, "y") and (button == "primary" or button == "secondary")
        x = number_field(event, "x")
        y = number_field(event, "y")
        n = model.size
        if !valid or x >= n or y >= n {
            model
        } else {
            i = y * n + x
            spot = "${(y + 1).to_str()} ${(x + 1).to_str()}"
            current = List.get(model.marks, i) ?? plain
            move =
                if button == "primary" {
                    if current == shaded { "clear ${spot}" } else { "shade ${spot}" }
                } else if current == circled {
                    "clear ${spot}"
                } else {
                    "circle ${spot}"
                }
            apply_move(model, move)
        }
    }
    Err(_) => model
}

## ---- views -----------------------------------------------------------------------

mark_char : U64 -> Str
mark_char = |m| if m == shaded { "#" } else if m == circled { "o" } else { "." }

mark_rows : Model -> List(Str)
mark_rows = |model| List.map(range(0, model.size), |r| Str.join_with(List.map(List.sublist(model.marks, { start: r * model.size, len: model.size }), mark_char), ""))

digit_rows : Model -> List(Str)
digit_rows = |model| List.map(range(0, model.size), |r| Str.join_with(List.map(List.sublist(model.digits, { start: r * model.size, len: model.size }), |d| d.to_str()), ""))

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
    lines = List.map(range(0, n), |r| "${pad_left((r + 1).to_str(), 2)} ${Str.join_with(List.map(range(0, n), |c| cell_text(r * n + c)), "")}")
    header = "   ${Str.join_with(List.map(range(1, n + 1), |c| pad_left(c.to_str(), 2)), " ")}"
    status =
        if model.won {
            "SOLVED in ${List.len(model.history).to_str()} moves"
        } else {
            linked = if connected(n, dark_of(model)) { "connected" } else { "split" }
            "Repeats ${List.len(dups).to_str()} - touching ${List.len(near).to_str()} - white cells ${linked} - moves ${List.len(model.history).to_str()}"
        }
    help = "shade|circle|clear|select <row> <col>, s o . on the selected cell, reset, new <seed> [5|6|7|8]"
    Str.join_with(List.concat(List.concat(["HITORI ${n.to_str()}x${n.to_str()} seed=${model.seed.to_str()}", header], lines), [status, help]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## The public projection: the digits, the player's marks and which cells
## break a rule. The generator's shading is never included.
records : Model -> Str
records = |model| encode(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("hitori") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "size", value: RocJson.Number(model.size.to_str()) },
        { key: "digits", value: json_strings(digit_rows(model)) },
        { key: "marks", value: json_strings(mark_rows(model)) },
        { key: "selected", value: RocJson.Number(model.selected.to_str()) },
        { key: "duplicates", value: json_numbers(duplicates(model)) },
        { key: "touching", value: json_numbers(touching(model)) },
        { key: "connected", value: RocJson.Bool(connected(model.size, dark_of(model))) },
        { key: "moves", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("hitori") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "outcome", value: RocJson.String(if model.won { "won" } else { "in_progress" }) },
                { key: "summary", value: RocJson.String("${model.size.to_str()}x${model.size.to_str()} in ${List.len(model.history).to_str()} moves") },
            ]),
        },
    ]),
)

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: seed and size fix the deal and the history
## replays the moves. Marks and won are kept as checks.
snapshot : Model -> Str
snapshot = |model| encode(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "size", value: RocJson.Number(model.size.to_str()) },
        { key: "history", value: json_strings(model.history) },
        { key: "marks", value: json_strings(mark_rows(model)) },
        { key: "won", value: RocJson.Bool(model.won) },
    ]),
)

## Re-deal and replay; any move that does not apply, or a check field that
## disagrees with the replay, restores a fresh seed-zero game.
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        n = number_field(doc, "size")
        well_formed = number_field(doc, "version") == 1 and has_numeric_field(doc, "seed") and List.contains(sizes, n)
        if !well_formed {
            init(0)
        } else {
            base = deal(number_field(doc, "seed"), n)
            replayed = List.fold(strings_field(doc, "history"), { model: base, ok: Bool.True }, |acc, move| {
                next = apply_move(acc.model, move)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            m = replayed.model
            consistent = replayed.ok and strings_field(doc, "marks") == mark_rows(m) and bool_field(doc, "won") == m.won
            if consistent { m } else { init(0) }
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

range : U64, U64 -> List(U64)
range = |a, b| if b <= a { [] } else { List.map_with_index(List.repeat(0, b - a), |_z, i| a + i) }

lower : Str -> Str
lower = |s| match Str.from_utf8(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) {
    Ok(t) => t
    Err(_) => ""
}

pad_left : Str, U64 -> Str
pad_left = |text, width| {
    len = List.len(Str.to_utf8(text))
    if len >= width { text } else { "${Str.join_with(List.repeat(" ", width - len), "")}${text}" }
}

set_at : List(U64), U64, U64 -> List(U64)
set_at = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

set_bool : List(Bool), U64, Bool -> List(Bool)
set_bool = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

json_strings : List(Str) -> RocJson
json_strings = |items| RocJson.Array(List.map(items, |text| RocJson.String(text)))
json_numbers : List(U64) -> RocJson
json_numbers = |items| RocJson.Array(List.map(items, |v| RocJson.Number(v.to_str())))
encode = |json| match RocJson.encode(json) { Ok(text) => text Err(_) => "{}" }
field = |json, key| match RocJson.get(json, key) { Ok(value) => value Err(_) => RocJson.Null }
string_value = |json| match RocJson.as_string(json) { Ok(value) => value Err(_) => "" }
string_field = |json, key| string_value(field(json, key))
bool_field = |json, key| match RocJson.as_bool(field(json, key)) { Ok(value) => value Err(_) => Bool.False }
has_numeric_field = |json, key| match RocJson.as_number(field(json, key)) {
    Ok(text) => match U64.from_str(text) { Ok(_) => Bool.True Err(_) => Bool.False }
    Err(_) => Bool.False
}
number_value = |json| match RocJson.as_number(json) { Ok(text) => match U64.from_str(text) { Ok(n) => n Err(_) => 0 } Err(_) => 0 }
number_field = |json, key| number_value(field(json, key))
strings_field = |json, key| match RocJson.as_array(field(json, key)) { Ok(values) => List.map(values, string_value) Err(_) => [] }

## ---- deterministic test oracle -------------------------------------------------

## One `shade` per cell of the generator's shading, in reading order.
solving_moves : Model -> List(Str)
solving_moves = |model| {
    n = model.size
    cells = List.keep_if(range(0, n * n), |i| List.get(model.answer, i) ?? Bool.False)
    List.map(cells, |i| "shade ${(i / n + 1).to_str()} ${(i % n + 1).to_str()}")
}

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

click : Str, U64, U64 -> Str
click = |button, x, y| "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"${button}\",\"is_click\":true,\"x\":${x.to_str()},\"y\":${y.to_str()}}"

## Deals are deterministic and every size is reachable from the seed.
expect deal(11, 6) == deal(11, 6)
expect init(0).size == 5 and init(1).size == 6 and init(2).size == 7 and init(3).size == 8
expect deal(1, 7).digits != deal(2, 7).digits

## The generator's shading keeps shaded cells apart and the rest connected,
## shades something, and leaves every line free of repeats.
expect List.all(range(0, 12), |s| {
    g = init(s)
    answered = { ..g, marks: List.map(g.answer, |b| if b { shaded } else { plain }) }
    List.any(g.answer, |b| b) and solved(answered) and List.all(g.digits, |d| d >= 1 and d <= g.size)
})

## The fresh deal has repeats to resolve and is not already solved.
expect List.all(range(0, 8), |s| !(List.is_empty(duplicates(init(s)))) and !(init(s).won))

## Illegal moves leave the state unchanged.
expect {
    g = deal(4, 5)
    List.all(
        ["shade 0 1", "shade 6 1", "shade 1 x", "clear 1 1", "circle 1", "fill 1 1", "s", "o", "dance", "new x", "new 1 4", "reset", click("middle", 0, 0), click("primary", 5, 0), "{\"type\":\"pointer\"}"],
        |bad| update(g, 0, bad) == g,
    )
}
expect {
    g = update(deal(4, 5), 0, "shade 1 1")
    update(g, 0, "shade 1 1") == g and List.len(g.history) == 1
}

## Shorthand on the selection and pointer clicks.
expect {
    g = deal(4, 5)
    a = update(g, 0, "select 2 3")
    b = update(a, 0, "S")
    c = update(b, 0, "o")
    d = update(c, 0, ".")
    a.selected == 7 and (List.get(b.marks, 7) ?? 0) == shaded and (List.get(c.marks, 7) ?? 0) == circled and (List.get(d.marks, 7) ?? 9) == plain and d.history == ["select 2 3", "shade 2 3", "circle 2 3", "clear 2 3"] and update(a, 0, "select 2 3") == a
}
expect {
    g = deal(4, 5)
    a = update(g, 0, click("primary", 2, 1))
    b = update(a, 0, click("primary", 2, 1))
    c = update(b, 0, click("secondary", 2, 1))
    d = update(c, 0, click("secondary", 2, 1))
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
    done.won and !(play(g, List.drop_last(moves, 1)).won) and update(done, 0, "clear 1 1") == done and Str.contains(view(done), "SOLVED")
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
expect update(update(deal(2, 5), 0, "shade 1 1"), 0, "reset") == deal(2, 5)
expect update(deal(2, 5), 0, "new 7 8") == deal(7, 8) and update(deal(2, 5), 0, "new 7") == init(7)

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
