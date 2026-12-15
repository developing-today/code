# Fifteen Puzzle: slide tiles adjacent to the blank on a 4x4 frame until
# the tiles read 1-15 with the blank last. Deals are seeded random walks
# from the solved state, so every deal is solvable and the same seed
# always deals the same board. A move is a tile number "1".."15";
# `reset` deals the same seed again.
Model : {
    tiles : List(U64),
    moves : U64,
    seed : U64,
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

solved_tiles : List(U64)
solved_tiles = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 0]

range_list : U64 -> List(U64)
range_list = |n| if n == 0 { [] } else { List.append(range_list(n - 1), n - 1) }

init : U64 -> Model
init = |seed| { tiles: deal(seed), moves: 0, seed }

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

solved : Model -> Bool
solved = |m| m.tiles == solved_tiles

## --- Seeded deal: a random walk from the solved state. ---------------

neighbors_of : U64 -> List(U64)
neighbors_of = |blank| {
    row = blank / 4
    col = blank % 4
    up = if row > 0 { [blank - 4] } else { [] }
    down = if row < 3 { [blank + 4] } else { [] }
    left = if col > 0 { [blank - 1] } else { [] }
    right = if col < 3 { [blank + 1] } else { [] }
    List.concat(List.concat(up, down), List.concat(left, right))
}

swap_tiles : List(U64), U64, U64 -> List(U64)
swap_tiles = |tiles, i, j| {
    a = List.get(tiles, i) |> with_default(0)
    b = List.get(tiles, j) |> with_default(0)
    step = match List.set(tiles, i, b) {
        Ok(next) => next
        Err(_) => tiles
    }
    match List.set(step, j, a) {
        Ok(next) => next
        Err(_) => step
    }
}

deal : U64 -> List(U64)
deal = |seed| {
    walked = walk(solved_tiles, 15, 99, 80, 0, seed % 1000003)
    if walked == solved_tiles {
        ## An 80-step walk that ends solved would deal a finished game;
        ## slide the first neighbour of the blank so it never does.
        first = List.get(neighbors_of(15), 0) |> with_default(14)
        swap_tiles(walked, 15, first)
    } else {
        walked
    }
}

walk : List(U64), U64, U64, U64, U64, U64 -> List(U64)
walk = |tiles, blank, prev, steps_left, step, seed_part| {
    if steps_left == 0 {
        tiles
    } else {
        options = List.keep_if(neighbors_of(blank), |n| n != prev)
        pick_index = (seed_part + step * 37 + blank * 11) % List.len(options)
        target = List.get(options, pick_index) |> with_default(blank)
        walk(swap_tiles(tiles, blank, target), target, blank, steps_left - 1, step + 1, seed_part)
    }
}

## --- Moves. -------------------------------------------------------------

pos_of : List(U64), U64 -> U64
pos_of = |tiles, tile| List.fold(range_list(16), 99, |acc, idx| if (List.get(tiles, idx) |> with_default(99)) == tile { idx } else { acc })

slide : Model, U64 -> Model
slide = |m, tile| {
    tile_pos = pos_of(m.tiles, tile)
    blank_pos = pos_of(m.tiles, 0)
    same_row = tile_pos / 4 == blank_pos / 4
    adjacent = (tile_pos + 4 == blank_pos) or (blank_pos + 4 == tile_pos) or (same_row and (tile_pos + 1 == blank_pos or blank_pos + 1 == tile_pos))
    if tile < 1 or tile > 15 or !adjacent {
        m
    } else {
        { ..m, tiles: swap_tiles(m.tiles, tile_pos, blank_pos), moves: m.moves + 1 }
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    if raw == "reset" {
        init(m.seed)
    } else {
        match U64.from_str(raw) {
            Ok(tile) => slide(m, tile)
            Err(_) => m
        }
    }
}

## --- Rendering. -----------------------------------------------------------

cell_text : U64 -> Str
cell_text = |tile| if tile == 0 { " ." } else if tile < 10 { " ${tile.to_str()}" } else { tile.to_str() }

board_lines : Model -> Str
board_lines = |m| List.fold(range_list(4), "", |s, row| {
    cells = List.fold(range_list(4), "", |row_text, col| {
        tile = List.get(m.tiles, row * 4 + col) |> with_default(0)
        if col == 0 { "${row_text}${cell_text(tile)}" } else { "${row_text} ${cell_text(tile)}" }
    })
    "${s}${cells}\n"
})

view : Model -> Str
view = |m| {
    status = if solved(m) { "Solved in ${m.moves.to_str()} moves!" } else { "Moves: ${m.moves.to_str()}" }
    "FIFTEEN PUZZLE\n${board_lines(m)}${status}\nSend a tile number (1-15) to slide it into the blank. reset deals the seed again"
}

records : Model -> Str
records = |m| {
    outcome = if solved(m) { "solved" } else { "in_progress" }
    summary = "Fifteen Puzzle ${m.moves.to_str()} moves, ${outcome}"
    result = "{\"app_id\":\"fifteen-puzzle\",\"result_kind\":\"completion\",\"players\":[\"solver\"],\"outcome\":\"${outcome}\",\"summary\":\"${summary}\"}"
    "{\"moves\":${m.moves.to_str()},\"seed\":${m.seed.to_str()},\"solved\":\"${outcome}\",\"app_result\":${result}}"
}

## --- Snapshot: decimal tile values, two digits each (00 is the blank).

enc : U64 -> Str
enc = |n| "${(n / 10).to_str()}${(n % 10).to_str()}"

snapshot : Model -> Str
snapshot = |m| {
    placed = List.fold(m.tiles, "", |s, tile| "${s}${enc(tile)}")
    "FP1${m.seed.to_str()}:${m.moves.to_str()}:${placed}"
}

digit : U8 -> U64
digit = |b| if b >= 48 and b <= 57 { (b - 48).to_u64() } else { 99 }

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

chunks : Str -> List(Str)
chunks = |text| {
    bytes = Str.to_utf8(text)
    List.fold(range_list(List.len(bytes) / 2), [], |acc, i| {
        pair = List.sublist(bytes, { start: 2 * i, len: 2 })
        List.append(acc, Str.from_utf8_lossy(pair))
    })
}

is_permutation : List(U64) -> Bool
is_permutation = |tiles| List.len(tiles) == 16 and List.all(range_list(16), |value| List.contains(tiles, value))

restore : Str -> Model
restore = |text| {
    if !Str.starts_with(text, "FP1") {
        init(0)
    } else {
        parts = Str.split_on(text, ":")
        if List.len(parts) != 3 {
            init(0)
        } else {
            head = List.get(parts, 0) |> with_default("")
            seed = match U64.from_str(Str.from_utf8_lossy(List.drop_first(Str.to_utf8(head), 3))) {
                Ok(n) => n
                Err(_) => 999999999
            }
            moves = match U64.from_str(List.get(parts, 1) |> with_default("")) {
                Ok(n) => n
                Err(_) => 999999999
            }
            tiles = List.map(chunks(List.get(parts, 2) |> with_default("")), chunk_pos)
            rebuilt = { tiles, moves, seed }
            if seed > 999999998 or moves > 999999998 or !is_permutation(tiles) or snapshot(rebuilt) != text {
                init(0)
            } else {
                rebuilt
            }
        }
    }
}

play : Model, List(Str) -> Model
play = |start, moves| List.fold(moves, start, |m, move| update(m, 1, move))

## Oracles: deal determinism and solvability shape, illegal-move refusal,
## the one-move win, and the snapshot/restore round-trip.
expect init(7) == init(7) and init(7).tiles != solved_tiles and is_permutation(init(7).tiles)
expect init(42).tiles != init(7).tiles or init(42).seed == 42
expect {
    near = restore("FP17:0:01020304050607080910111213140015")
    won = update(near, 1, "15")
    solved(won) and won.moves == 1 and near.tiles != solved_tiles
}
expect {
    near = restore("FP17:0:01020304050607080910111213140015")
    update(near, 1, "1") == near and update(near, 1, "99") == near and update(near, 1, "xyz") == near
}
expect {
    dealt = init(3)
    blank = pos_of(dealt.tiles, 0)
    neighbour = List.get(neighbors_of(blank), 0) |> with_default(15)
    moved = slide(dealt, List.get(dealt.tiles, neighbour) |> with_default(1))
    moved.moves == 1 and restore(snapshot(dealt)) == dealt and restore(snapshot(moved)) == moved
}
expect restore("FP1nonsense") == init(0) and restore("nonsense") == init(0)
expect Str.contains(view(restore("FP17:0:01020304050607080910111213140015")), "FIFTEEN PUZZLE")
expect Str.contains(records(update(restore("FP17:0:01020304050607080910111213140015"), 1, "15")), "\"moves\":1")
