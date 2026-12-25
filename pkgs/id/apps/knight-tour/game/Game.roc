# Knight's Tour: move a knight in L-steps to unvisited squares.
# A move is two digits "rc" (row, column). `size 5`, `size 6` or
# `size 8` starts a fresh board, `hint` toggles a Warnsdorff hint
# (the legal move with the fewest onward moves), `undo` takes back
# the last move, and `reset` restarts from the seeded start square.
# A tour wins by visiting every square; having no legal move first
# is a dead end.
Model : {
    seed : U64,
    size : U64,
    visited : List(U64),
    hint_on : Bool,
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
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: view,
    }
}

## Result.with_default does not exist in the pinned Roc nightly;
## this is the local equivalent.
with_default : Try(a, e), a -> a
with_default = |result, fallback| match result {
    Ok(value) => value
    Err(_) => fallback
}

init : U64 -> Model
init = |seed| { seed, size: 8, visited: [seed % 64], hint_on: Bool.False }

fresh : U64, U64 -> Model
fresh = |seed, size| { seed, size, visited: [seed % (size * size)], hint_on: Bool.False }

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

## The list [0, 1, ..., n-1], built recursively.
range_list : U64 -> List(U64)
range_list = |n| if n == 0 { [] } else { List.append(range_list(n - 1), n - 1) }

row_of : Model, U64 -> U64
row_of = |m, pos| pos / m.size

col_of : Model, U64 -> U64
col_of = |m, pos| pos % m.size

diff : U64, U64 -> U64
diff = |a, b| if a >= b { a - b } else { b - a }

is_knight_move : Model, U64, U64 -> Bool
is_knight_move = |m, from, to| {
    dr = diff(row_of(m, from), row_of(m, to))
    dc = diff(col_of(m, from), col_of(m, to))
    (dr == 1 and dc == 2) or (dr == 2 and dc == 1)
}

current : Model -> U64
current = |m| List.last(m.visited) |> with_default(0)

legal_moves : Model -> List(U64)
legal_moves = |m|
    List.keep_if(range_list(m.size * m.size), |pos|
        !List.contains(m.visited, pos) and is_knight_move(m, current(m), pos))

won : Model -> Bool
won = |m| List.len(m.visited) == m.size * m.size

stuck : Model -> Bool
stuck = |m| !won(m) and List.is_empty(legal_moves(m))

## Warnsdorff: the legal move with the fewest onward moves.
hint : Model -> U64
hint = |m|
    List.fold(legal_moves(m), 999, |best, pos|
        if best == 999 or degree_of(m, pos) < degree_of(m, best) or (degree_of(m, pos) == degree_of(m, best) and pos < best) { pos } else { best })

degree_of : Model, U64 -> U64
degree_of = |m, pos|
    List.len(List.keep_if(range_list(m.size * m.size), |next|
        !List.contains(m.visited, next) and next != pos and is_knight_move(m, pos, next)))

digit : U8 -> U64
digit = |b| if b >= 48 and b <= 57 { (b - 48).to_u64() } else { 99 }

move_of : Model, Str -> U64
move_of = |m, text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) != 2 {
        999
    } else {
        r = digit(List.get(bytes, 0) |> with_default(0))
        c = digit(List.get(bytes, 1) |> with_default(0))
        if r >= m.size or c >= m.size { 999 } else { r * m.size + c }
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    if raw == "reset" {
        fresh(m.seed, m.size)
    } else if raw == "next" and (won(m) or stuck(m)) {
        fresh(m.seed + 1, m.size)
    } else if raw == "go" {
        if won(m) or stuck(m) { m } else { step_pos(m, hint(m)) }
    } else if raw == "hint" {
        { ..m, hint_on: !m.hint_on }
    } else if raw == "undo" {
        if List.len(m.visited) > 1 { { ..m, visited: List.drop_last(m.visited, 1) } } else { m }
    } else if raw == "size 5" {
        fresh(m.seed, 5)
    } else if raw == "size 6" {
        fresh(m.seed, 6)
    } else if raw == "size 8" {
        fresh(m.seed, 8)
    } else {
        step_pos(m, move_of(m, raw))
    }
}

## Move to a board position when it is a legal knight move.
step_pos : Model, U64 -> Model
step_pos = |m, pos|
    if won(m) {
        m
    } else if List.contains(legal_moves(m), pos) {
        { ..m, visited: List.append(m.visited, pos) }
    } else {
        m
    }

## A two-digit decimal position from a snapshot chunk.
chunk_pos : Str -> U64
chunk_pos = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) != 2 {
        999
    } else {
        hi = digit(List.get(bytes, 0) |> with_default(0))
        lo = digit(List.get(bytes, 1) |> with_default(0))
        if hi > 9 or lo > 9 { 999 } else { hi * 10 + lo }
    }
}

pad : U64 -> Str
pad = |n| if n < 10 { " ${n.to_str()}" } else { n.to_str() }

board : Model -> Str
board = |m|
    List.fold(range_list(m.size * m.size), "", |s, pos| {
        step = List.fold_with_index(m.visited, 0, |found, visited_pos, i| if visited_pos == pos { i + 1 } else { found })
        legal = legal_moves(m)
        cell =
            if pos == current(m) { " K" }
            else if step != 0 { pad(step) }
            else if List.contains(legal, pos) { " *" }
            else { " ." }
        if col_of(m, pos) == m.size - 1 { "${s}${cell}\n" } else { "${s}${cell}" }
    })

view : Model -> Str
view = |m| {
    total = m.size * m.size
    score = List.len(m.visited) * 10
    status =
        if won(m) { "Tour complete! ${score.to_str()} pts. [Next] new start  [Reset]" }
        else if stuck(m) { "Dead end at ${List.len(m.visited).to_str()}/${total.to_str()} (${score.to_str()} pts). [Undo] [Next] [Reset]" }
        else { "Visited ${List.len(m.visited).to_str()}/${total.to_str()}  ${score.to_str()} pts  ${List.len(legal_moves(m)).to_str()} moves" }
    moves = Str.join_with(List.map(legal_moves(m), |pos| "[${(pos / m.size).to_str()}${(pos % m.size).to_str()}]"), " ")
    hint_line = if m.hint_on and !won(m) and !stuck(m) { "\nHint: ${(hint(m) / m.size).to_str()}${(hint(m) % m.size).to_str()} (fewest onward moves)" } else { "" }
    "KNIGHT'S TOUR ${m.size.to_str()}x${m.size.to_str()}\n${board(m)}${status}${hint_line}\nMoves ${moves}\nSend two digits rc, or [Go] hinted move. [Hint] [Undo] size 5|6|8 [Reset]"
}

records : Model -> Str
records = |m| {
    outcome = if won(m) { "tour_complete" } else if stuck(m) { "dead_end" } else { "in_progress" }
    summary = "Knight's Tour ${List.len(m.visited).to_str()} of ${(m.size * m.size).to_str()} squares on a ${m.size.to_str()}x${m.size.to_str()} board"
    result = "{\"app_id\":\"knight-tour\",\"result_kind\":\"completion\",\"players\":[\"rider\"],\"outcome\":\"${outcome}\",\"score\":${(List.len(m.visited) * 10).to_str()},\"summary\":\"${summary}\"}"
    "{\"visited\":${List.len(m.visited).to_str()},\"size\":${m.size.to_str()},\"score\":${(List.len(m.visited) * 10).to_str()},\"app_result\":${result}}"
}

enc : U64 -> Str
enc = |n| "${(n / 10).to_str()}${(n % 10).to_str()}"

snapshot : Model -> Str
snapshot = |m| {
    moves = List.fold(List.drop_first(m.visited, 1), "", |s, pos| "${s}${enc(pos)}")
    "K2${m.size.to_str()}:${m.seed.to_str()}:${if m.hint_on { "h" } else { "" }}${moves}"
}

play : Model, List(Str) -> Model
play = |start, moves| List.fold(moves, start, |m, move| update(m, 1, move))

## Split a string of digit pairs into two-character moves.
chunks : Str -> List(Str)
chunks = |text| {
    bytes = Str.to_utf8(text)
    List.fold(range_list(List.len(bytes) / 2), [], |acc, i| {
        pair = List.sublist(bytes, { start: 2 * i, len: 2 })
        List.append(acc, Str.from_utf8_lossy(pair))
    })
}

restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, ":")
    if List.len(parts) != 3 or !((List.get(parts, 0) |> with_default("") |> Str.starts_with("K1")) or (List.get(parts, 0) |> with_default("") |> Str.starts_with("K2"))) {
        init(0)
    } else {
        size = U64.from_str(Str.from_utf8_lossy(List.drop_first(Str.to_utf8(List.get(parts, 0) |> with_default("")), 2))) |> with_default(0)
        moves_text = List.get(parts, 2) |> with_default("")
        # Any seed is fine: a browser starts the game with the clock.
        match U64.from_str(List.get(parts, 1) |> with_default("")) {
            Ok(seed) if size == 5 or size == 6 or size == 8 => {
                hint_on = Str.starts_with(moves_text, "h")
                plain = if hint_on { Str.from_utf8_lossy(List.drop_first(Str.to_utf8(moves_text), 1)) } else { moves_text }
                rebuilt0 = List.fold(List.map(chunks(plain), chunk_pos), fresh(seed, size), |acc, pos| step_pos(acc, pos))
                rebuilt = { ..rebuilt0, hint_on: hint_on }
                if snapshot(rebuilt) == text or (Str.starts_with(text, "K1") and snapshot({ ..rebuilt, hint_on: Bool.False }) == "K2${Str.from_utf8_lossy(List.drop_first(Str.to_utf8(text), 2))}") { rebuilt } else { init(0) }
            }
            _ => init(0)
        }
    }
}

expect init(0).visited == [0] and init(65).visited == [1]
expect hint(init(0)) == 10
expect {
    tour = play(init(0), ["12", "24", "05", "17", "36", "57", "65"])
    tour.visited == [0, 10, 20, 5, 15, 30, 47, 53] and restore(snapshot(tour)) == tour
}
expect {
    # Seed 1766560007919 starts on square 47, the end of row 5.
    tour = play(init(1766560007919), ["hint"])
    tour.visited == [47] and restore(snapshot(tour)).seed == 1766560007919
}
expect play(init(0), ["11", "00", "99", "1"]) == init(0)
expect play(init(0), ["12", "00"]) == play(init(0), ["12"])
expect play(init(0), ["12", "undo"]).visited == [0]
expect update(init(0), 1, "reset") == init(0)
expect {
    small = update(init(0), 1, "size 5")
    small.size == 5 and small.visited == [0] and snapshot(small) == "K25:0:"
}
expect {
    toggled = update(init(0), 1, "hint")
    toggled.hint_on and !(update(toggled, 1, "hint")).hint_on
}
expect Str.contains(view(play(init(0), ["12"])), "Visited 2/64")
expect Str.contains(records(play(init(0), ["12"])), "\"visited\":2")
expect restore("K18:0:10") == play(init(0), ["12"]) and restore("K19:0:") == init(0) and restore("junk") == init(0)
expect restore(snapshot(update(init(0), 1, "hint"))) == update(init(0), 1, "hint")
expect update(init(0), 1, "go").visited == [0, 10]
expect Str.contains(view(init(0)), "[12]") and Str.contains(view(init(0)), " K")
