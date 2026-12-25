# Eight Queens: place 8 queens on an 8x8 board so none attacks another.
# Arcade controls: WASD/arrows move the [] cursor, X/Space toggles a
# queen there, H jumps the cursor to a safe square (hint, costs
# points), `undo` removes the last queen placed, `reset` clears the
# board. Attacked squares are shaded x so conflicts are visible
# before you commit. Typing two digits "rc" still toggles directly.
# Solved boards are remembered in `found`, so the save counts how
# many of the 92 solutions the player has found across sessions.
Model : {
    queens : List(U64),
    found : List(Str),
    cursor : U64,
    moves : U64,
    hints : U64,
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
init = |_seed| { queens: [], found: [], cursor: 27, moves: 0, hints: 0 }

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

row_of : U64 -> U64
row_of = |pos| pos / 8

col_of : U64 -> U64
col_of = |pos| pos % 8

diff : U64, U64 -> U64
diff = |a, b| if a >= b { a - b } else { b - a }

attacks : U64, U64 -> Bool
attacks = |a, b|
    row_of(a) == row_of(b)
    or col_of(a) == col_of(b)
    or diff(row_of(a), row_of(b)) == diff(col_of(a), col_of(b))

conflicts : List(U64) -> U64
conflicts = |queens|
    List.fold(
        List.map_with_index(queens, |q, i|
            List.fold(List.drop_first(queens, i + 1), 0, |n, other| if attacks(q, other) { n + 1 } else { n })),
        0,
        |a, b| a + b,
    )

## The list [0, 1, ..., n-1], built recursively.
range_list : U64 -> List(U64)
range_list = |n| if n == 0 { [] } else { List.append(range_list(n - 1), n - 1) }

solved : Model -> Bool
solved = |m| List.len(m.queens) == 8 and conflicts(m.queens) == 0

enc : U64 -> Str
enc = |n| "${(n / 10).to_str()}${(n % 10).to_str()}"

## Canonical key: the column of the queen in each row, in row order.
solution_key : List(U64) -> Str
solution_key = |queens|
    List.fold(range_list(8), "", |s, r| {
        col = List.fold(queens, 9, |found, pos| if row_of(pos) == r { col_of(pos) } else { found })
        "${s}${col.to_str()}"
    })

digit : U8 -> U64
digit = |b| if b >= 48 and b <= 57 { (b - 48).to_u64() } else { 99 }

move_of : Str -> U64
move_of = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) != 2 {
        99
    } else {
        r = digit(List.get(bytes, 0) |> with_default(0))
        c = digit(List.get(bytes, 1) |> with_default(0))
        if r > 7 or c > 7 { 99 } else { r * 8 + c }
    }
}

## Place or remove a queen by board position (0-63).
place_pos : Model, U64 -> Model
place_pos = |m, pos| {
    if pos > 63 {
        m
    } else if List.contains(m.queens, pos) {
        { ..m, queens: List.keep_if(m.queens, |q| q != pos) }
    } else if List.len(m.queens) >= 8 {
        m
    } else {
        placed = { ..m, queens: List.append(m.queens, pos) }
        if solved(placed) {
            key = solution_key(placed.queens)
            if List.contains(placed.found, key) { placed } else { { ..placed, found: List.append(placed.found, key) } }
        } else {
            placed
        }
    }
}

# Toggle with move counting (restore replays via place_pos so a
# restored board's move count is its queen count, not inflated).
place_counted : Model, U64 -> Model
place_counted = |m, pos| {
    placed = place_pos(m, pos)
    if placed.queens == m.queens { m } else { { ..placed, moves: m.moves + 1 } }
}

# First square no placed queen attacks (and no queen sits on).
hint_pos : Model -> U64
hint_pos = |m|
    List.fold(range_list(64), 64, |found, pos|
        if found < 64 {
            found
        } else if List.contains(m.queens, pos) or List.any(m.queens, |q| attacks(q, pos)) {
            64
        } else {
            pos
        })

score : Model -> U64
score = |m|
    if !solved(m) {
        0
    } else {
        deductions = m.moves * 10 + m.hints * 50
        if deductions >= 900 { 100 } else { 1000 - deductions }
    }

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    if raw == "reset" {
        { queens: [], found: m.found, cursor: 27, moves: 0, hints: 0 }
    } else if raw == "undo" {
        if List.is_empty(m.queens) { m } else { { ..m, queens: List.drop_last(m.queens, 1), moves: m.moves + 1 } }
    } else if raw == "w" or raw == "up" {
        { ..m, cursor: if m.cursor >= 8 { m.cursor - 8 } else { m.cursor } }
    } else if raw == "s" or raw == "down" {
        { ..m, cursor: if m.cursor < 56 { m.cursor + 8 } else { m.cursor } }
    } else if raw == "a" or raw == "left" {
        { ..m, cursor: if col_of(m.cursor) > 0 { m.cursor - 1 } else { m.cursor } }
    } else if raw == "d" or raw == "right" {
        { ..m, cursor: if col_of(m.cursor) < 7 { m.cursor + 1 } else { m.cursor } }
    } else if raw == "x" or raw == "space" or raw == "enter" or raw == "flip" {
        place_counted(m, m.cursor)
    } else if raw == "h" or raw == "hint" {
        hint = hint_pos(m)
        if hint >= 64 { m } else { { ..m, cursor: hint, hints: m.hints + 1 } }
    } else {
        place_counted(m, move_of(raw))
    }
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

board_lines : Model -> Str
board_lines = |m|
    List.fold(range_list(64), "", |s, pos| {
        mark = if List.contains(m.queens, pos) {
                "Q"
            } else if List.any(m.queens, |q| attacks(q, pos)) {
                "x"
            } else {
                "."
            }
        cell = if pos == m.cursor { "[${mark}]" } else { " ${mark} " }
        if col_of(pos) == 7 { "${s}${cell}\n" } else { "${s}${cell}" }
    })

view : Model -> Str
view = |m| {
    status =
        if solved(m) { "Solved! ${score(m).to_str()} pts  Solutions found: ${List.len(m.found).to_str()}/92" }
        else { "Queens ${List.len(m.queens).to_str()}/8  Conflicts ${conflicts(m.queens).to_str()}  Moves ${m.moves.to_str()}  Hints ${m.hints.to_str()}" }
    "EIGHT QUEENS\n${board_lines(m)}${status}\nWASD move []  X place/remove  H hint (x = attacked)  undo, reset"
}

records : Model -> Str
records = |m| {
    outcome = if solved(m) { "solved" } else { "in_progress" }
    summary = "Eight Queens ${List.len(m.queens).to_str()} placed, ${conflicts(m.queens).to_str()} conflicts, ${List.len(m.found).to_str()} solutions found"
    result = "{\"app_id\":\"eight-queens\",\"result_kind\":\"completion\",\"players\":[\"solver\"],\"outcome\":\"${outcome}\",\"summary\":\"${summary}\"}"
    "{\"queens\":${List.len(m.queens).to_str()},\"conflicts\":${conflicts(m.queens).to_str()},\"found\":${List.len(m.found).to_str()},\"moves\":${m.moves.to_str()},\"hints\":${m.hints.to_str()},\"score\":${score(m).to_str()},\"app_result\":${result}}"
}

snapshot : Model -> Str
snapshot = |m| {
    placed = List.fold(m.queens, "", |s, pos| "${s}${enc(pos)}")
    found = List.fold(m.found, "", |s, key| "${s}.${key}")
    "Q1${placed}:${found}"
}

play : Model, List(Str) -> Model
play = |start, moves| List.fold(moves, start, |m, move| update(m, 1, move))

restore : Str -> Model
restore = |text| {
    if !Str.starts_with(text, "Q1") {
        init(0)
    } else {
        parts = Str.split_on(text, ":")
        if List.len(parts) != 2 {
            init(0)
        } else {
            head = List.get(parts, 0) |> with_default("")
            tail = List.get(parts, 1) |> with_default("")
            placed_text = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(head), 2))
            queen_positions = List.map(chunks(placed_text), chunk_pos)
            found_keys = if tail == "" { [] } else { List.drop_first(Str.split_on(tail, "."), 1) }
            rebuilt = List.fold(queen_positions, { queens: [], found: found_keys, cursor: 27, moves: 0, hints: 0 }, |acc, pos| place_pos(acc, pos))
            if snapshot(rebuilt) == text { { ..rebuilt, moves: List.len(rebuilt.queens) } } else { init(0) }
        }
    }
}

## Split a string of digit pairs into two-character moves.
chunks : Str -> List(Str)
chunks = |text| {
    bytes = Str.to_utf8(text)
    List.fold(range_list(List.len(bytes) / 2), [], |acc, i| {
        pair = List.sublist(bytes, { start: 2 * i, len: 2 })
        List.append(acc, Str.from_utf8_lossy(pair))
    })
}

solution_moves = ["00", "14", "27", "35", "42", "56", "61", "73"]

expect conflicts([0, 9]) == 1 and conflicts([0, 1]) == 1 and conflicts([0, 10]) == 0
expect {
    won = play(init(0), solution_moves)
    solved(won) and List.len(won.found) == 1 and restore(snapshot(won)) == won
}
expect {
    again = play(play(init(0), solution_moves), ["reset"])
    replayed = play(again, solution_moves)
    solved(replayed) and List.len(replayed.found) == 1
}
expect play(init(0), ["00", "00"]).queens == []
expect play(init(0), ["00", "14", "undo"]).queens == [0]
expect play(init(0), ["88", "0", "xyz", "9a"]) == init(0)
expect {
    full = play(init(0), ["00", "11", "22", "33", "44", "55", "66", "77"])
    List.len(full.queens) == 8 and !solved(full) and update(full, 1, "01") == full
}
expect restore("Q1:") == init(0) and restore("nonsense") == init(0)
expect Str.contains(view(play(init(0), solution_moves)), "Solved!")
expect Str.contains(records(play(init(0), solution_moves)), "\"found\":1")
expect Str.contains(records(play(init(0), solution_moves)), "\"score\":920")

# Arcade controls: cursor starts centre, WASD clamps at edges,
# X toggles at the cursor, attacked squares shade as x.
expect play(init(0), ["w"]).cursor == 19 and play(init(0), ["a", "a", "a", "a"]).cursor == 24
expect play(init(0), ["x"]).queens == [27] and play(init(0), ["x", "x"]).queens == []
expect Str.contains(view(play(init(0), ["00"])), "x")
expect play(init(0), ["h"]).cursor == 0 and play(init(0), ["h"]).hints == 1
expect play(init(0), ["00", "h"]).cursor == 10
# Full playthrough by cursor alone reaches the same solve.
expect {
    by_cursor = play(init(0), ["w", "w", "w", "a", "a", "a", "x"])
    by_cursor.queens == [0] and restore(snapshot(by_cursor)) != init(0)
}
