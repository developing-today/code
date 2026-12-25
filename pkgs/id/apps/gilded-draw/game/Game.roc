# Five hands of Jacks or Better. Choice is a card index and pick
# stores five hold bits. A draw replaces unheld cards left to right.
import lib.RocText
import rng.Rng
import kit.Tape

Model : {
    seed : U64, rng : U64, chips : U64, rounds : U64,
    cards : List(U64), reserve : List(U64), active : Bool,
    choice : U64, pick : U64, kept : U64, logbook : Str,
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
}

text_at : List(Str), U64 -> Str
text_at = |items, i| match List.get(items, i) {
    Ok(s) => s
    Err(_) => ""
}

# A fresh single deck per hand. Pull a uniform index from the
# shrinking pool for each card and reserve the same count every hand.
Shoe : { pool : List(U64), cards : List(U64), rng : U64 }

shoe : U64, U64 -> Shoe
shoe = |rng, count| {
    pool = List.map_with_index(List.repeat("", 52), |_v, i| i)
    initial = { pool: pool, cards: [], rng: rng }
    List.fold(List.repeat("", count), initial, |s, _v| {
        pick = Rng.park_miller_sample(s.rng, List.len(s.pool))
        card = (List.get(s.pool, pick.index) ?? 0)
        {
            rng: pick.rng,
            cards: List.append(s.cards, card),
            pool: List.keep_if(s.pool, |c| c != card),
        }
    })
}

face : U64 -> Str
face = |c| {
    symbol = text_at(["A", "2", "3", "4", "5", "6", "7", "8", "9", "T", "J", "Q", "K"], c % 13)
    suit = text_at(["C", "D", "H", "S"], c / 13)
    "${symbol}${suit}"
}

faces : List(U64) -> Str
faces = |cards| Str.join_with(List.map(cards, face), " ")

init : U64 -> Model
init = |seed| {
    seed: seed % 2147483646, rng: seed % 2147483646 + 1, chips: 5, rounds: 0,
    cards: [], reserve: [], active: Bool.False,
    choice: 0, pick: 0, kept: 0, logbook: "",
}

weights : List(U64)
weights = [1, 2, 4, 8, 16]

held : U64, U64 -> Bool
held = |mask, bit| (mask / bit) % 2 == 1

# One count per rank. A high ace needs the explicit T-J-Q-K-A
# pattern. The sliding five-rank run already covers A-2-3-4-5.
rank : List(U64) -> U64
rank = |cards| {
    ranks = List.map_with_index(List.repeat("", 13), |_v, i| i)
    counts = List.map(ranks, |r| List.len(List.keep_if(cards, |c| c % 13 == r)))
    pairs = List.len(List.keep_if(counts, |n| n == 2))
    high = List.any([0, 10, 11, 12], |i| (List.get(counts, i) ?? 0) == 2)
    trips = List.any(counts, |n| n == 3)
    flush = List.all(cards, |c| c / 13 == (List.get(cards, 0) ?? 0) / 13)
    top = List.all([0, 9, 10, 11, 12], |i| (List.get(counts, i) ?? 0) == 1)
    straight = top or List.any([0, 1, 2, 3, 4, 5, 6, 7, 8], |start|
        List.all([0, 1, 2, 3, 4], |i| (List.get(counts, start + i) ?? 0) == 1))
    if top and flush { 10 }
    else if straight and flush { 9 }
    else if List.any(counts, |n| n == 4) { 8 }
    else if trips and pairs == 1 { 7 }
    else if flush { 6 }
    else if straight { 5 }
    else if trips { 4 }
    else if pairs == 2 { 3 }
    else if high { 2 }
    else if pairs == 1 { 1 }
    else { 0 }
}

label : U64 -> Str
label = |r| text_at([
    "High card", "Low pair", "Jacks or better", "Two pair", "Three of a kind",
    "Straight", "Flush", "Full house", "Four of a kind", "Straight flush", "Royal flush",
], r)

award : U64 -> U64
award = |r| (List.get([0, 0, 1, 2, 3, 4, 6, 9, 25, 50, 250], r) ?? 0)

select_at : Model, U64, U64 -> Model
select_at = |m, choice, pick|
    if !m.active or choice > 4 or pick > 31 { m }
    else { { ..m, choice: choice, pick: pick } }

deal : Model -> Model
deal = |m| {
    hand = shoe(m.rng, 10)
    {
        ..m, cards: List.sublist(hand.cards, { start: 0, len: 5 }),
        reserve: List.drop_first(hand.cards, 5), rng: hand.rng,
        active: Bool.True, kept: 0, logbook: "${m.logbook}00",
    }
}

draw : Model -> Model
draw = |m| {
    result = List.fold(weights, { cards: [], used: 0 }, |acc, bit| {
        keep = held(m.pick, bit)
        card = if keep { (List.get(m.cards, List.len(acc.cards)) ?? 0) } else { (List.get(m.reserve, acc.used) ?? 0) }
        { cards: List.append(acc.cards, card), used: if keep { acc.used } else { acc.used + 1 } }
    })
    paid = award(rank(result.cards))
    {
        ..m, cards: result.cards, reserve: [], active: Bool.False,
        chips: m.chips - 1 + paid, rounds: m.rounds + 1,
        kept: m.pick, choice: 0, pick: 0,
        logbook: "${m.logbook}${digit(m.choice)}${digit(m.pick)}",
    }
}

# Word/button aliases canonicalise to the tape keys.
normalize : Str -> Str
normalize = |ev|
    if ev == "left" { "a" } else if ev == "right" { "d" }
    else if ev == "hold" { "z" }
    else if ev == "deal" or ev == "draw" or ev == "play" or ev == "enter" { "x" }
    else if ev == "hint" { "h" } else if ev == "next" { "n" }
    else { ev }

# Suggested holds: a made hand stays pat; otherwise keep pairs/trips
# and every jack-or-better card (aces included).
hint_pick : Model -> U64
hint_pick = |m|
    if rank(m.cards) >= 5 { 31 }
    else {
        List.fold(List.map_with_index(m.cards, |card, i| (card, i)), 0, |mask, pair| {
            r = pair.0 % 13
            copies = List.len(List.keep_if(m.cards, |c| c % 13 == r))
            if copies >= 2 or r == 0 or r >= 10 { mask + (List.get(weights, pair.1) ?? 0) } else { mask }
        })
    }

update : Model, U64, Str -> Model
update = |m, _pid, ev| step(m, normalize(ev))

step : Model, Str -> Model
step = |m, ev|
    if ev == "reset" { init(m.seed) }
    else if outcome(m) != "in_progress" { if ev == "n" { init(m.seed + 1) } else { m } }
    else if ev == "h" and m.active { select_at(m, m.choice, hint_pick(m)) }
    else if ev == "x" { if m.active { draw(m) } else { deal(m) } }
    else if ev == "a" { select_at(m, (m.choice + 4) % 5, m.pick) }
    else if ev == "d" { select_at(m, (m.choice + 1) % 5, m.pick) }
    else if ev == "z" {
        bit = (List.get(weights, m.choice) ?? 0)
        mask = if held(m.pick, bit) { m.pick - bit } else { m.pick + bit }
        select_at(m, m.choice, mask)
    } else { m }

view : Model -> Str
view = |m| {
    head = "GILDED DRAW  ${m.rounds.to_str()}/5  Play chips ${m.chips.to_str()}"
    empty = List.is_empty(m.cards)
    cards = if empty { "?? ?? ?? ?? ??" } else { faces(m.cards) }
    mask = if m.active { m.pick } else { m.kept }
    locks = Str.join_with(List.map(weights, |bit| if held(mask, bit) { "H " } else { "- " }), " ")
    cursor = Str.join_with(List.map_with_index(weights, |_v, i| if m.active and i == m.choice { "^ " } else { ". " }), " ")
    r = if empty { 0 } else { rank(m.cards) }
    status =
        if empty { "Jacks or better to score" }
        else if m.active { "Hand  ${label(r)}" }
        else { "${label(r)}  returns ${award(r).to_str()}" }
    table = "${cards}\n${locks}\n${cursor}\n${status}"
    result = outcome(m)
    prompt =
        if result != "in_progress" { "${result}  N next run   reset replay" }
        else if m.active { "A/D move ^   Z hold H   H hint   X draw" }
        else { "X deal for 1 chip   Goal finish above 5" }
    "${head}\n${table}\n${prompt}\n[Left] [Right] [Hold] [Hint] [Deal] [Next]\nJJ+ 1  Two pair 2  Trips 3\nRun 4  Flush 6  House 9  Four 25\nStraight flush 50  Royal 250"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

outcome : Model -> Str
outcome = |m|
    if m.rounds < 5 and m.chips >= 1 { "in_progress" }
    else if m.chips > 5 { "won" }
    else if m.chips == 5 { "draw" }
    else { "lost" }

records : Model -> Str
records = |m| {
    result = outcome(m)
    chips = m.chips.to_str()
    rounds = m.rounds.to_str()
    "{\"chips\":${chips},\"rounds\":${rounds},\"app_result\":{\"app_id\":\"gilded-draw\",\"result_kind\":\"completion\",\"players\":[\"guest\"],\"outcome\":\"${result}\",\"score\":${chips},\"summary\":\"${chips} fictional chips, ${result}\"}}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |acc, b| update(acc, 1, b))

seed_value : List(U8) -> U64
seed_value = |bytes| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 2, len: 11 }))) {
    Ok(n) => if n >= 10000000000 { n - 10000000000 } else { 0 }
    Err(_) => 0
}

# Save the two current selectors plus two digits per committed action.
# Free cursor motion never extends this log. Rebuild chips by replay.
digit : U64 -> Str
digit = |n| match List.get(Str.to_utf8("0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ_"), n) {
    Ok(b) => RocText.text_of([b])
    Err(_) => "?"
}

number : List(U8), U64 -> U64
number = |bytes, i| match List.get(bytes, i) {
    Ok(b) =>
        if b >= 48 and b <= 57 { b.to_u64() - 48 }
        else if b >= 65 and b <= 90 { b.to_u64() - 55 }
        else if b == 95 { 36 }
        else { 37 }
    Err(_) => 37
}

snapshot : Model -> Str
snapshot = |m| {
    seed = m.seed + 10000000000
    "G1${seed.to_str()}${digit(m.choice)}${digit(m.pick)}${m.logbook}"
}

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    if n < 15 or n > 35 or n % 2 != 1 {
        init(0)
    } else {
        ids = List.map_with_index(List.repeat("", (n - 15) / 2), |_v, i| i)
        replay = List.fold(ids, init(seed_value(bytes)), |m, i| {
            chosen = select_at(m, number(bytes, 15 + i * 2), number(bytes, 16 + i * 2))
            update(chosen, 1, "x")
        })
        candidate = select_at(replay, number(bytes, 13), number(bytes, 14))
        if snapshot(candidate) == s { candidate } else { init(0) }
    }
}

expect rank([0, 1, 2, 3, 4]) == 9 and rank([13, 1, 2, 3, 4]) == 5
expect rank([9, 10, 11, 12, 0]) == 10 and rank([9, 23, 11, 12, 0]) == 5
expect rank([0, 13, 26, 39, 1]) == 8 and rank([0, 13, 26, 1, 14]) == 7
expect rank([1, 2, 4, 6, 8]) == 6 and rank([0, 13, 26, 1, 5]) == 4
expect rank([1, 14, 2, 15, 7]) == 3 and rank([10, 23, 1, 8, 5]) == 2
expect rank([9, 22, 1, 8, 5]) == 1 and rank([9, 21, 1, 7, 5]) == 0
expect play(init(0), "xdzaazx").cards == [9, 39, 17, 5, 0]
expect play(init(0), "xzdzdzdzdzx").cards == play(init(0), "x").cards
expect play(init(0), "xzz") == play(init(0), "x")

finish = play(init(0), "xdzaazxxxxxxxxzdzdzx")
expect finish.rounds == 5 and finish.chips == 7 and outcome(finish) == "won"
expect Str.contains(records(finish), "\"score\":7")
expect update(finish, 0, "tick") == finish and play(finish, "axdz") == finish
expect update(finish, 1, "reset") == init(0)
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}xx") == init(0)
expect restore("bad") == init(0) and restore("ZZ1000000000000") == init(0)
expect {
    pending = play(init(2147483645), "xdz")
    restore(snapshot(pending)) == pending and update(pending, 1, "reset") == init(2147483645)
}
expect update(init(1), 1, "tick") == init(1) and update(init(0), 1, "?") == init(0)

expect rank(finish.cards) == 4 and finish.kept == 7

# Lane SA: hint holds the pair of aces on the seed-zero deal; next run.
expect update(play(init(0), "x"), 1, "hint").pick != 0
    and update(play(init(0), "x"), 1, "right") == update(play(init(0), "x"), 1, "d")
    and Str.contains(view(init(0)), "[Hold] [Hint] [Deal]")
    and update({ ..init(0), rounds: 5, chips: 7 }, 1, "next") == init(1)
