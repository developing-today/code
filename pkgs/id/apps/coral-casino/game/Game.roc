# Six hands of open-table Twenty-One, 24 fictional chips each.
# A fresh 52-card deck per round and one common S17 dealer.
Model : {
    seed : U64, rng : U64, humans : U64, difficulty : U64, seat : U64,
    scores : List(U64), path : Str, notice : Str, done : Bool,
    rounds : U64, live : Bool, deck : List(U64), hands : List(List(U64)),
    dealer : List(U64), stakes : List(U64),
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

seats : List(U64)
seats = [1, 2, 3, 4]

at : List(U64), U64 -> U64
at = |items, i| match List.get(items, i) {
    Ok(n) => n
    Err(_) => 0
}

put : List(U64), U64, U64 -> List(U64)
put = |items, i, n| match List.set(items, i, n) {
    Ok(changed) => changed
    Err(_) => items
}

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

char_at : Str, U64 -> Str
char_at = |s, i| match List.get(Str.to_utf8(s), i) {
    Ok(b) => as_text([b])
    Err(_) => ""
}

number : List(U8), U64, U64 -> U64
number = |bytes, start, len| match U64.from_str(as_text(List.sublist(bytes, { start: start, len: len }))) {
    Ok(n) => n
    Err(_) => 0
}

# Park-Miller states 1..2147483646. Reject the short last block.
Draw : { rng : U64, index : U64 }
sample : U64, U64 -> Draw
sample = |rng, width| {
    next = (rng * 48271) % 2147483647
    raw = next - 1
    if raw >= 2147483646 - (2147483646 % width) {
        sample(next, width)
    } else { { rng: next, index: raw % width } }
}

Deck : { cards : List(U64), rng : U64 }
shuffle : List(U64), U64 -> Deck
shuffle = |cards, rng| {
    order = List.map_with_index(cards, |_v, i| List.len(cards) - 1 - i)
    List.fold(order, { cards: cards, rng: rng }, |prev, i| {
        pick = sample(prev.rng, i + 1)
        j = pick.index
        swapped = put(put(prev.cards, i, at(prev.cards, j)), j, at(prev.cards, i))
        { cards: swapped, rng: pick.rng }
    })
}

init : U64 -> Model
init = |seed| {
    seed: seed % 2147483646, rng: seed % 2147483646 + 1, humans: 1, difficulty: 2, seat: 1,
    scores: [24, 24, 24, 24], path: "", notice: "Most play chips wins.", done: Bool.False,
    rounds: 0, live: Bool.False, deck: [], hands: [], dealer: [], stakes: [2, 2, 2, 2],
}

hand : Model, U64 -> List(U64)
hand = |m, p| match List.get(m.hands, p - 1) {
    Ok(cards) => cards
    Err(_) => []
}

face : U64 -> Str
face = |card| "${char_at("A23456789TJQK", card % 13)}${char_at("CDHS", card / 13)}"

labels : List(U64) -> Str
labels = |cards| Str.join_with(List.map(cards, face), " ")

low_total : List(U64) -> U64
low_total = |cards| List.fold(cards, 0, |acc, c| acc + (if c % 13 >= 9 { 10 } else { c % 13 + 1 }))

soft : List(U64) -> Bool
soft = |cards| low_total(cards) <= 11 and List.any(cards, |c| c % 13 == 0)

total : List(U64) -> U64
total = |cards| low_total(cards) + (if soft(cards) { 10 } else { 0 })

natural : List(U64) -> Bool
natural = |cards| List.len(cards) == 2 and total(cards) == 21

# A two-card 21 beats a drawn 21. Player bust loses even on dealer bust.
payout : List(U64), List(U64), U64, U64 -> U64
payout = |cards, dealer, chips, stake| {
    p = total(cards)
    d = total(dealer)
    if natural(cards) { if natural(dealer) { chips } else { chips + 3 } }
    else if p > 21 or natural(dealer) { chips - stake }
    else if d > 21 or p > d { chips + stake }
    else if p == d { chips }
    else { chips - stake }
}

settle : Model -> Model
settle = |m| {
    dealer = List.fold(m.deck, m.dealer, |cards, c| if total(cards) < 17 { List.append(cards, c) } else { cards })
    scores = List.map(seats, |p| payout(hand(m, p), dealer, at(m.scores, p - 1), at(m.stakes, p - 1)))
    changes = List.map_with_index(scores, |n, i| {
        before = at(m.scores, i)
        if n > before { "+${(n - before).to_str()}" }
        else if n < before { "-${(before - n).to_str()}" }
        else { "push" }
    })
    rounds = m.rounds + 1
    {
        ..m, dealer: dealer, deck: [], seat: 1, live: Bool.False, scores: scores,
        rounds: rounds, done: rounds == 6, notice: "P1-P4  ${Str.join_with(changes, "  ")}",
    }
}

# Skip completed naturals. A dealer natural resolves before anyone bets more.
advance : Model, U64 -> Model
advance = |m, after| {
    waiting = List.keep_if(seats, |p| p > after and !natural(hand(m, p)))
    if natural(m.dealer) or List.is_empty(waiting) { settle(m) }
    else { { ..m, seat: at(waiting, 0) } }
}

deal : Model -> Model
deal = |m| {
    deck = shuffle(List.map_with_index(List.repeat("", 52), |_v, i| i), m.rng)
    hands = List.map(seats, |p| [at(deck.cards, p - 1), at(deck.cards, p + 4)])
    dealer = [at(deck.cards, 4), at(deck.cards, 9)]
    advance({
        ..m, hands: hands, dealer: dealer, stakes: [2, 2, 2, 2], rng: deck.rng,
        live: Bool.True, deck: List.drop_first(deck.cards, 10), notice: "Stake 2   Dealer stands on 17",
    }, 0)
}

# The CPU sees only its own hand and the dealer's face-up card.
policy : List(U64), U64, U64 -> Str
policy = |cards, upcard, level| {
    value = total(cards)
    up = total([upcard])
    weak = up >= 2 and up <= 6
    double = List.len(cards) == 2 and !soft(cards) and (value == 11 or (value == 10 and up <= 9) or (value == 9 and weak))
    if level == 1 { if value < 13 { "x" } else { "z" } }
    else if level == 2 { if value < 17 { "x" } else { "z" } }
    else if double { "d" }
    else if soft(cards) { if value < 18 or (value == 18 and up >= 9) { "x" } else { "z" } }
    else if value >= 17 or (value >= 13 and weak) or (value == 12 and up >= 4 and weak) { "z" }
    else { "x" }
}

act : Model, Str -> Model
act = |m, key| {
    cards = hand(m, m.seat)
    if !m.live { if key == "x" { deal(m) } else { m } }
    else if key == "z" { advance(m, m.seat) }
    else if key == "x" or (key == "d" and List.len(cards) == 2) {
        drawn = List.append(cards, at(m.deck, 0))
        hands = match List.set(m.hands, m.seat - 1, drawn) {
            Ok(updated) => updated
            Err(_) => m.hands
        }
        stakes = if key == "d" { put(m.stakes, m.seat - 1, 4) } else { m.stakes }
        hit = { ..m, hands: hands, stakes: stakes, deck: List.drop_first(m.deck, 1) }
        if key == "d" or total(drawn) >= 21 { advance(hit, m.seat) } else { hit }
    } else { m }
}

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.done { m }
    else if m.path == "" and key == "u" { { ..m, humans: m.humans % 4 + 1 } }
    else if m.path == "" and key == "v" { { ..m, difficulty: m.difficulty % 3 + 1 } }
    else if (cpu(m) and key != "c") or (!cpu(m) and key == "c") { m }
    else {
        move =
            if key == "b" or key == "c" {
                if m.live { policy(hand(m, m.seat), at(m.dealer, 0), m.difficulty) } else { "x" }
            }
            else { key }
        next = act(m, move)
        if next == m { m } else { { ..next, path: "${m.path}${key}" } }
    }

view : Model -> Str
view = |m| {
    round = if m.live { m.rounds + 1 } else { m.rounds }
    header = "CORAL CASINO  ${round.to_str()}/6  Play chips"
    dealer =
        if m.live { "${face(at(m.dealer, 0))} ??" }
        else if m.rounds == 0 { "?? ??" }
        else { "${labels(m.dealer)}  / ${total(m.dealer).to_str()}" }
    rows = List.map(seats, |p| {
        cards = hand(m, p)
        pointer = if m.live and m.seat == p { ">" } else { " " }
        status =
            if List.is_empty(cards) { "?? ??" }
            else if natural(cards) { "${labels(cards)}  / BJ" }
            else {
                doubled = if at(m.stakes, p - 1) == 4 { " x2" } else { "" }
                "${labels(cards)}  / ${total(cards).to_str()}${doubled}"
            }
        "P${p.to_str()}${pointer}  ${status}"
    })
    hint =
        if m.done { "Six hands complete" }
        else if !m.live { "X deal   Natural pays 3" }
        else if List.len(hand(m, m.seat)) == 2 { "X hit  Z stand  D double" }
        else { "X hit  Z stand" }
    "${header}\n${standings(m)}\nDealer  ${dealer}\n${Str.join_with(rows, "\n")}\n${m.notice}\n${hint}\n${settings(m)}"
}

# Six deals. Even a hand of the eleven lowest cards reaches 21,
# so each seat can execute at most ten hit/stand commands per deal.
high : List(U64) -> U64
high = |values| List.fold(values, 0, |a, b| if a > b { a } else { b })

outcome : Model -> Str
outcome = |m|
    if !m.done { "in_progress" }
    else {
        best = high(m.scores)
        leaders = List.keep_if(seats, |p| at(m.scores, p - 1) == best)
        if List.len(leaders) > 1 { "draw" } else { "p${at(leaders, 0).to_str()}" }
    }

cpu : Model -> Bool
cpu = |m| !m.done and m.seat > m.humans

standings : Model -> Str
standings = |m| Str.join_with(List.map(seats, |p| {
    who = if p > m.humans { "C" } else { "P" }
    "${who}${p.to_str()} ${at(m.scores, p - 1).to_str()}"
}), "   ")

settings : Model -> Str
settings = |m| {
    level = if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }
    if m.done { "${outcome(m)}  /  reset to replay" }
    else if cpu(m) { "P${m.seat.to_str()} CPU  /  C advance" }
    else if m.path == "" { "U humans ${m.humans.to_str()}  V ${level}  B auto" }
    else { "P${m.seat.to_str()} to play  /  B auto" }
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

records : Model -> Str
records = |m| {
    phase = outcome(m)
    score = high(m.scores).to_str()
    automatic = if cpu(m) { "true" } else { "false" }
    summary = "Coral Casino ${phase}, ${standings(m)}"
    result = "{\"app_id\":\"coral-casino\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score},\"outcome\":\"${phase}\",\"summary\":\"${summary}\"}"
    points = "\"p1\":${at(m.scores, 0).to_str()},\"p2\":${at(m.scores, 1).to_str()},\"p3\":${at(m.scores, 2).to_str()},\"p4\":${at(m.scores, 3).to_str()}"
    "{${points},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${automatic},\"score\":${score},\"app_result\":${result}}"
}

play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |acc, b| update(acc, 1, as_text([b])))

# Recompute scores and secret information from the initial seed. Reject
# noncanonical, invalid or trailing actions by exact round-trip equality.
snapshot : Model -> Str
snapshot = |m| {
    seed = m.seed + 10000000000
    "C4${seed.to_str()}${m.humans.to_str()}${m.difficulty.to_str()}${m.path}"
}

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    if n < 15 or n > 261 { init(0) }
    else {
        seed = number(bytes, 2, 11)
        humans = number(bytes, 13, 1)
        difficulty = number(bytes, 14, 1)
        if seed < 10000000000 or humans < 1 or humans > 4 or difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            start = init(seed - 10000000000)
            ready = { ..start, humans: humans, difficulty: difficulty }
            candidate = play(ready, as_text(List.drop_first(bytes, 15)))
            if snapshot(candidate) == s { candidate } else { init(0) }
        }
    }
}

# Oracles: user setup cycles, ABI projections and denial of invalid moves.
expect play(init(3), "uuuuvvv?c") == init(3)
expect play(init(3), "uuvv").humans == 3 and play(init(3), "uuvv").difficulty == 1
expect restore(snapshot(play(init(3), "uuvv"))) == play(init(3), "uuvv")
expect restore("bad") == init(0) and restore("XK1000000000012") == init(0)
expect update(init(10), 1, "tick") == init(10)
expect layout(init(4), 320, 480) == view(init(4)) and Str.contains(wants(init(4)), "subscribe")
expect Str.contains(records(init(3)), "\"cpu\":false") and Str.contains(records(init(3)), "\"humans\":1")
expect outcome({ ..init(4), done: Bool.True, scores: [2, 4, 4, 1] }) == "draw"
expect outcome({ ..init(4), done: Bool.True, scores: [2, 3, 4, 1] }) == "p3"

# Oracles: exhaustive settlement classes and known hands.
expect low_total([0, 13, 8]) == 11 and soft([0, 13, 8]) and total([0, 13, 8]) == 21
expect total([0, 13, 8, 9]) == 21 and !soft([0, 13, 8, 9])
expect labels([0, 25, 35, 43]) == "AC KD TH 5S"
expect payout([0, 12], [9, 6, 3], 24, 2) == 27 and payout([0, 12], [13, 25], 24, 2) == 24
expect payout([9, 6, 3], [0, 12], 24, 4) == 20 and payout([9, 7], [11, 7], 24, 2) == 24
expect payout([9, 10, 11], [12, 7, 6], 24, 2) == 22 and payout([9, 5], [12, 7, 6], 24, 2) == 26
expect payout([9, 5], [12, 7], 24, 2) == 22 and payout([9, 8], [12, 7], 24, 4) == 28
expect policy([6, 5], 9, 1) == "z" and policy([6, 5], 9, 2) == "x"
expect policy([6, 5], 4, 3) == "z" and policy([5, 4], 6, 3) == "d" and policy([0, 6], 6, 3) == "z"
expect policy([0, 6], 8, 3) == "x" and policy([0, 5], 6, 3) == "x"
expect {
    partial = { ..init(1), live: Bool.True, hands: [[0, 12], [1, 2], [3, 4], [5, 6]], deck: [7, 8], dealer: [0, 5] }
    second = advance(partial, 0)
    doubled = update(second, 1, "c")
    hit = act(second, "x")
    second.seat == 2 and doubled == { ..hit, path: "c" } and act(hit, "d") == hit and
        update(second, 1, "x") == second and act(second, "d").seat == 3 and
        act(second, "d").stakes == [2, 4, 2, 2] and settle(partial).dealer == [0, 5]
}
expect play(init(1), "dz") == init(1) and play(init(1), "xuv") == deal_with_log
deal_with_log = update(init(1), 1, "x")
expect restore(snapshot(deal_with_log)) == deal_with_log
expect Str.contains(view(init(1)), "Dealer  ?? ??") and Str.contains(view(deal_with_log), "CORAL CASINO")
expect {
    deck = shuffle([1, 2, 3, 4], 17)
    List.all(seats, |p| List.len(List.keep_if(deck.cards, |c| c == p)) == 1)
}

# A full game, scoring bounds, terminal immutability and replay identity.
finish = List.fold(List.repeat("", 246), init(2147483645), |m, _v| update(m, 1, if cpu(m) { "c" } else { "b" }))
expect finish.done and finish.rounds == 6 and !cpu(finish) and outcome(finish) != "in_progress"
expect List.all(finish.scores, |chips| chips <= 48) and Str.contains(records(finish), "coral-casino")
expect play(finish, "acedvxzb") == finish and update(finish, 1, "reset") == init(2147483645)
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}x") == init(0)
