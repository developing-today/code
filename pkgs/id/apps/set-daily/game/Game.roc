# Set Daily: 12 Set cards are dealt; a set is three cards where every
# attribute (shape, count, colour, shading) is all-same or all-different.
# Deals are seeded shuffles drawn until the board holds exactly 6 sets.
# A move is three board positions "0 4 7"; `reset` deals the seed again.
Model : {
    board : List(U64),
    found : List(Str),
    outcome : Str,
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

range_list : U64 -> List(U64)
range_list = |n| if n == 0 { [] } else { List.append(range_list(n - 1), n - 1) }

init : U64 -> Model
init = |seed| { board: deal(seed % 2147483648), found: [], outcome: "ready", seed }

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

complete : Model -> Bool
complete = |m| List.len(m.found) == 6

## --- Cards. A card id 0-80 packs four base-3 attributes:
## shading = id % 3, colour = (id / 3) % 3, count = (id / 9) % 3,
## shape = (id / 27) % 3. Three cards are a set exactly when every
## attribute sums to 0 mod 3 (all-same sums to 0, 3 or 6 scaled; the
## all-different case sums 0 + 1 + 2 = 3, also 0 mod 3 after weighting).

attr : U64, U64 -> U64
attr = |card, divisor| (card / divisor) % 3

is_set : U64, U64, U64 -> Bool
is_set = |a, b, c| List.all([1, 3, 9, 27], |d| (attr(a, d) + attr(b, d) + attr(c, d)) % 3 == 0)

card_at : List(U64), U64 -> U64
card_at = |board, idx| List.get(board, idx) |> with_default(999)

count_sets : List(U64) -> U64
count_sets = |board| List.fold(range_list(12), 0, |acc, i| List.fold(range_list(12), acc, |acc2, j| List.fold(range_list(12), acc2, |acc3, k| if i < j and j < k and is_set(card_at(board, i), card_at(board, j), card_at(board, k)) { acc3 + 1 } else { acc3 })))

## Every set on the board as a position call "i j k", in index order.
set_calls : List(U64) -> List(Str)
set_calls = |board| List.fold(range_list(12), [], |acc, i| List.fold(range_list(12), acc, |acc2, j| List.fold(range_list(12), acc2, |acc3, k| if i < j and j < k and is_set(card_at(board, i), card_at(board, j), card_at(board, k)) { List.append(acc3, "${i.to_str()} ${j.to_str()} ${k.to_str()}") } else { acc3 })))

## --- Seeded deal. A glibc-style LCG kept under 2^31, so every product
## stays far below the U64 overflow limit.

next_rng : U64 -> U64
next_rng = |state| (state * 1103515245 + 12345) % 2147483648

swap_cards : List(U64), U64, U64 -> List(U64)
swap_cards = |deck, i, j| {
    a = List.get(deck, i) |> with_default(0)
    b = List.get(deck, j) |> with_default(0)
    step = match List.set(deck, i, b) {
        Ok(next) => next
        Err(_) => deck
    }
    match List.set(step, j, a) {
        Ok(next) => next
        Err(_) => step
    }
}

shuffle_from : List(U64), U64, U64 -> { deck : List(U64), rng : U64 }
shuffle_from = |deck, i, rng| {
    if i == 0 {
        { deck, rng }
    } else {
        r = next_rng(rng)
        shuffle_from(swap_cards(deck, i, r % (i + 1)), i - 1, r)
    }
}

deal : U64 -> List(U64)
deal = |rng| deal_from(rng, 500)

deal_from : U64, U64 -> List(U64)
deal_from = |rng, fuel| {
    shuffled = shuffle_from(range_list(81), 80, rng)
    board = List.take_first(shuffled.deck, 12)
    if count_sets(board) == 6 or fuel == 0 {
        board
    } else {
        deal_from(shuffled.rng, fuel - 1)
    }
}

## --- Moves.

sort3 : U64, U64, U64 -> { lo : U64, mid : U64, hi : U64 }
sort3 = |a, b, c| {
    lo = if a <= b and a <= c { a } else if b <= c { b } else { c }
    hi = if a >= b and a >= c { a } else if b >= c { b } else { c }
    mid = a + b + c - lo - hi
    { lo, mid, hi }
}

set_key : U64, U64, U64 -> Str
set_key = |a, b, c| {
    sorted = sort3(a, b, c)
    "${sorted.lo.to_str()}-${sorted.mid.to_str()}-${sorted.hi.to_str()}"
}

parse_pos : Str -> U64
parse_pos = |text| match U64.from_str(text) {
    Ok(n) => n
    Err(_) => 99
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    if raw == "reset" {
        init(m.seed)
    } else {
        parts = Str.split_on(raw, " ")
        if List.len(parts) != 3 {
            { ..m, outcome: "refused" }
        } else {
            i = parse_pos(List.get(parts, 0) |> with_default(""))
            j = parse_pos(List.get(parts, 1) |> with_default(""))
            k = parse_pos(List.get(parts, 2) |> with_default(""))
            if i > 11 or j > 11 or k > 11 or i == j or j == k or i == k {
                { ..m, outcome: "refused" }
            } else {
                a = card_at(m.board, i)
                b = card_at(m.board, j)
                c = card_at(m.board, k)
                if !is_set(a, b, c) {
                    { ..m, outcome: "not_a_set" }
                } else if List.contains(m.found, set_key(a, b, c)) {
                    { ..m, outcome: "already" }
                } else {
                    { ..m, found: List.append(m.found, set_key(a, b, c)), outcome: "set" }
                }
            }
        }
    }
}

## --- Rendering.

pick : List(Str), U64 -> Str
pick = |options, idx| List.get(options, idx) |> with_default("?")

card_code : U64 -> Str
card_code = |card| {
    count = attr(card, 9) + 1
    shape = pick(["O", "W", "D"], attr(card, 27))
    colour = pick(["R", "G", "P"], attr(card, 3))
    shading = pick(["F", "H", "E"], attr(card, 1))
    "${count.to_str()}${shape}${colour}${shading}"
}

board_lines : Model -> Str
board_lines = |m| List.fold(range_list(12), "", |s, idx| "${s}${idx.to_str()}: ${card_code(card_at(m.board, idx))}\n")

view : Model -> Str
view = |m| {
    status = if complete(m) { "Complete! All 6 sets found." } else { "Sets found: ${List.len(m.found).to_str()}/6  Last: ${m.outcome}" }
    "SET DAILY\n${board_lines(m)}${status}\nSend three positions (e.g. 0 4 7) to call a set. reset deals the seed again"
}

records : Model -> Str
records = |m| {
    outcome = if complete(m) { "complete" } else { "in_progress" }
    summary = "Set Daily ${List.len(m.found).to_str()} of 6 sets found, last ${m.outcome}"
    result = "{\"app_id\":\"set-daily\",\"result_kind\":\"completion\",\"players\":[\"solver\"],\"outcome\":\"${outcome}\",\"summary\":\"${summary}\"}"
    "{\"found\":${List.len(m.found).to_str()},\"seed\":${m.seed.to_str()},\"outcome\":\"${m.outcome}\",\"app_result\":${result}}"
}

## --- Snapshot: decimal card ids, two digits each, plus found keys.

enc : U64 -> Str
enc = |n| "${(n / 10).to_str()}${(n % 10).to_str()}"

snapshot : Model -> Str
snapshot = |m| {
    placed = List.fold(m.board, "", |s, card| "${s}${enc(card)}")
    found = Str.join_with(m.found, ".")
    "SD1${m.seed.to_str()}:${placed}:${found}:${m.outcome}"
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

valid_board : List(U64) -> Bool
valid_board = |board| List.len(board) == 12 and List.all(board, |card| card < 81) and List.len(List.keep_if(range_list(81), |card| List.contains(board, card))) == 12 and count_sets(board) == 6

valid_found : List(U64), List(Str) -> Bool
valid_found = |board, found| List.all(found, |key| {
    parts = Str.split_on(key, "-")
    if List.len(parts) != 3 {
        Bool.False
    } else {
        a = parse_pos(List.get(parts, 0) |> with_default(""))
        b = parse_pos(List.get(parts, 1) |> with_default(""))
        c = parse_pos(List.get(parts, 2) |> with_default(""))
        a < 81 and b < 81 and c < 81 and a < b and b < c and is_set(a, b, c) and List.contains(board, a) and List.contains(board, b) and List.contains(board, c) and set_key(a, b, c) == key
    }
})

restore : Str -> Model
restore = |text| {
    if !Str.starts_with(text, "SD1") {
        init(0)
    } else {
        parts = Str.split_on(text, ":")
        if List.len(parts) != 4 {
            init(0)
        } else {
            head = List.get(parts, 0) |> with_default("")
            seed = match U64.from_str(Str.from_utf8_lossy(List.drop_first(Str.to_utf8(head), 3))) {
                Ok(n) => n
                Err(_) => 999999999999
            }
            board = List.map(chunks(List.get(parts, 1) |> with_default("")), chunk_pos)
            found_text = List.get(parts, 2) |> with_default("")
            found = if found_text == "" { [] } else { Str.split_on(found_text, ".") }
            outcome = List.get(parts, 3) |> with_default("")
            rebuilt = { board, found, outcome, seed }
            outcomes = ["ready", "set", "not_a_set", "already", "refused"]
            if seed > 999999999998 or !valid_board(board) or !valid_found(board, found) or !List.contains(outcomes, outcome) or snapshot(rebuilt) != text {
                init(0)
            } else {
                rebuilt
            }
        }
    }
}

play : Model, List(Str) -> Model
play = |start, moves| List.fold(moves, start, |m, move| update(m, 1, move))

## Oracles: the set rule on hand-checked triples, deal guarantees,
## a full playthrough using the board's own set list, wrong and repeated
## calls, and the snapshot/restore round-trip.
expect is_set(0, 1, 2) and is_set(0, 40, 80) and !is_set(0, 1, 3)
expect {
    dealt = init(1)
    dealt == init(1) and List.len(dealt.board) == 12 and count_sets(dealt.board) == 6 and List.len(set_calls(dealt.board)) == 6
}
expect {
    dealt = init(1)
    calls = set_calls(dealt.board)
    won = play(dealt, calls)
    complete(won) and List.len(won.found) == 6 and restore(snapshot(won)) == won
}
expect {
    dealt = init(5)
    first = List.get(set_calls(dealt.board), 0) |> with_default("")
    once = update(dealt, 1, first)
    twice = update(once, 1, first)
    once.outcome == "set" and List.len(once.found) == 1 and twice.outcome == "already" and List.len(twice.found) == 1 and restore(snapshot(once)) == once
}
expect {
    dealt = init(2)
    refused = update(dealt, 1, "0 0 1")
    refused.outcome == "refused" and refused.board == dealt.board and refused.found == []
}
expect restore("SD1nonsense") == init(0) and restore("nonsense") == init(0)
expect Str.contains(view(init(1)), "SET DAILY")
expect Str.contains(records(play(init(1), set_calls(init(1).board))), "\"found\":6")
