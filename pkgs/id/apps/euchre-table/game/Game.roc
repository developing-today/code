# Euchre Table. Four seats in clockwise order, partners two seats apart.
# Cards are rank * 4 + suit. Ranks 1..6 are 9 T J Q K A. The adjacent
# suits within each pair share a colour. Zero marks a vacated slot.
import lib.RocText
import kit.Tape

Model : {
    seed : U64, humans : U64, difficulty : U64, journal : Str,
    seat : U64, dealer : U64, stage : Str, hidden : Bool, pos : U64,
    pile : List(U64), up : U64, trump : U64, maker : U64, sleeping : U64,
    lead : U64, best : U64, taker : U64, table : Str, count : U64,
    odd : U64, even : U64, p1 : U64, p2 : U64, deals : U64,
    last : Str, report : Str, outcome : Str,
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

at : List(U64), U64 -> U64
at = |cards, i| match List.get(cards, i) {
    Ok(card) => card
    Err(_) => 0
}

swap_in : List(U64), U64, U64 -> List(U64)
swap_in = |cards, i, card| match List.set(cards, i, card) {
    Ok(changed) => changed
    Err(_) => cards
}

shuffle : U64 -> List(U64)
shuffle = |seed| {
    deck = List.map_with_index(List.repeat("", 24), |_slot, i| i + 4)
    shuffled = List.fold(deck, { pile: deck, rng: seed }, |prev, n| {
        i = 27 - n
        rng = (prev.rng * 48271 + 31) % 2147483647
        j = rng % (i + 1)
        swapped = swap_in(swap_in(prev.pile, i, at(prev.pile, j)), j, at(prev.pile, i))
        { pile: swapped, rng: rng }
    })
    shuffled.pile
}

suit : U64 -> Str
suit = |s|
    if s == 0 { "H" } else if s == 1 { "D" }
    else if s == 2 { "C" } else if s == 3 { "S" } else { "-" }

face : U64 -> Str
face = |card| {
    n = card / 4
    rank = if n == 1 { "9" } else if n == 2 { "T" } else if n == 3 { "J" }
        else if n == 4 { "Q" } else if n == 5 { "K" } else { "A" }
    if card == 0 { "--" } else { "${rank}${suit(card % 4)}" }
}

# The left bower leaves its printed suit entirely, even on lead.
effective : U64, U64 -> U64
effective = |card, trump|
    if card / 4 == 3 and (card % 4) / 2 == trump / 2 { trump } else { card % 4 }

strength : U64, U64, U64 -> U64
strength = |card, trump, led| {
    color = effective(card, trump)
    if card == 0 { 0 }
    else if color == trump and card / 4 == 3 { if card % 4 == trump { 29 } else { 28 } }
    else if color == trump { 20 + card / 4 }
    else if color == led { 10 + card / 4 }
    else { card / 4 }
}

legal : List(U64), U64, U64, U64 -> Bool
legal = |cards, trump, lead, card| {
    led = effective(lead, trump)
    lead == 0 or effective(card, trump) == led or !List.any(cards, |c| effective(c, trump) == led)
}

next_seat : U64, U64 -> U64
next_seat = |seat, sleeping| {
    next = seat % 4 + 1
    if next == sleeping { next % 4 + 1 } else { next }
}

turn : Model, U64, Str -> Model
turn = |m, seat, stage| {
    ..m, seat: seat, stage: stage, pos: 0,
    hidden: m.humans > 1 and seat <= m.humans and stage != "over",
}

deal : Model, U64 -> Model
deal = |m, dealer| {
    cards = shuffle(m.seed + 104729 * m.deals)
    fresh = {
        ..m, dealer: dealer, deals: m.deals + 1, pile: List.take_first(cards, 20),
        up: at(cards, 20), trump: 4, maker: 0, sleeping: 0, odd: 0, even: 0,
        lead: 0, best: 0, taker: 0, table: "", count: 0,
    }
    turn(fresh, next_seat(dealer, 0), "order")
}

init : U64 -> Model
init = |seed| deal({
    seed: seed % 1000000, humans: 1, difficulty: 2, journal: "",
    seat: 1, dealer: 4, stage: "order", hidden: Bool.False, pos: 0,
    pile: [], up: 0, trump: 4, maker: 0, sleeping: 0,
    lead: 0, best: 0, taker: 0, table: "", count: 0,
    odd: 0, even: 0, p1: 0, p2: 0, deals: 0, last: "",
    report: "P1 + P3 vs P2 + P4. First to 10.", outcome: "in_progress",
}, 4)

hand : Model -> List(U64)
hand = |m| {
    chunk = List.sublist(m.pile, { start: (m.seat - 1) * 5, len: 5 })
    held = List.keep_if(chunk, |card| card != 0)
    if m.stage == "discard" { List.append(held, m.up) } else { held }
}

choices : Model -> U64
choices = |m|
    if m.stage == "name" { 3 }
    else if m.stage == "order" or m.stage == "over" { 1 }
    else { List.len(hand(m)) }

candidate : Model, U64 -> U64
candidate = |m, pos|
    if m.stage == "order" { m.up % 4 } else { (m.up + 1 + pos) % 4 }

can_pass : Model -> Bool
can_pass = |m| m.stage == "order" or (m.stage == "name" and m.seat != m.dealer)

pass_bid : Model -> Model
pass_bid = |m| {
    stage = if m.seat == m.dealer { "name" } else { m.stage }
    turn({ ..m, last: "P${m.seat.to_str()} passed." }, next_seat(m.seat, 0), stage)
}

opening : Model -> Model
opening = |m| turn(m, next_seat(m.dealer, m.sleeping), "play")

call_bid : Model, U64, Bool -> Model
call_bid = |m, pos, alone| {
    sleeping = if alone { (m.seat + 1) % 4 + 1 } else { 0 }
    trump = candidate(m, pos)
    called = {
        ..m, maker: m.seat, sleeping: sleeping, trump: trump,
        last: "P${m.seat.to_str()} calls ${suit(trump)}.",
    }
    if m.stage == "order" and sleeping != m.dealer { turn(called, m.dealer, "discard") }
    else { opening(called) }
}

# A successful call pays one. A march pays two or four with no partner.
# Either kind of failed call awards the defenders two points.
settle : Model -> Model
settle = |m| {
    makers = if m.maker % 2 == 1 { m.odd } else { m.even }
    points = if makers < 3 { 2 } else if makers < 5 { 1 }
        else if m.sleeping != 0 { 4 } else { 2 }
    odd_won = m.odd > m.even
    p1 = if odd_won { m.p1 + points } else { m.p1 }
    p2 = if odd_won { m.p2 } else { m.p2 + points }
    outcome = if p1 >= 10 { "p1" } else if p2 >= 10 { "p2" } else { "in_progress" }
    team = if odd_won { "P1+3" } else { "P2+4" }
    result = if makers < 3 { "Euchre!" } else if makers == 5 { "March!" } else { "Made" }
    scored = {
        ..m, p1: p1, p2: p2, outcome: outcome,
        report: "${result} ${team} +${points.to_str()} (${m.odd.to_str()}-${m.even.to_str()})",
    }
    if outcome != "in_progress" { turn(scored, m.taker, "over") }
    else { deal(scored, next_seat(m.dealer, 0)) }
}

play_card : Model, U64 -> Model
play_card = |m, card| {
    lead = if m.count == 0 { card } else { m.lead }
    led = effective(lead, m.trump)
    wins = strength(card, m.trump, led) > strength(m.best, m.trump, led)
    taker = if wins { m.seat } else { m.taker }
    table = "${m.table} ${m.seat.to_str()}:${face(card)}"
    played = {
        ..m, pile: List.map(m.pile, |c| if c == card { 0 } else { c }),
        lead: lead, best: if wins { card } else { m.best }, taker: taker,
        table: table, count: m.count + 1,
    }
    size = if m.sleeping == 0 { 4 } else { 3 }
    if played.count < size {
        turn(played, next_seat(m.seat, m.sleeping), "play")
    } else {
        odd = if taker % 2 == 1 { m.odd + 1 } else { m.odd }
        even = if taker % 2 == 0 { m.even + 1 } else { m.even }
        cleared = {
            ..played, odd: odd, even: even, lead: 0, best: 0, count: 0,
            table: "", last: "${table} > P${taker.to_str()}",
        }
        if odd + even == 5 { settle(cleared) } else { turn(cleared, taker, "play") }
    }
}

# A bot evaluates only its own cards, the public upcard, and current trick.
# No lookahead into opponents' hands or the deck.
bid_value : Model, U64 -> U64
bid_value = |m, trump| {
    cards = hand(m)
    held = if m.stage == "order" and m.seat == m.dealer { List.append(cards, m.up) } else { cards }
    List.fold(held, 0, |total, card| {
        value = strength(card, trump, 4)
        points =
            if m.difficulty == 2 { if value > 20 { 4 } else { 0 } }
            else if value == 29 { 8 }
            else if value == 28 { 6 }
            else if value >= 25 { 5 }
            else if value > 20 { 3 }
            else if value == 6 { 2 }
            else { 0 }
        total + points
    })
}

bid_bot : Model -> U64
bid_bot = |m| {
    n = choices(m)
    if m.difficulty == 1 {
        if can_pass(m) and m.seat % 2 == m.up % 2 { 9 } else { (m.up + m.seat) % n }
    } else {
        bids = List.take_first([0, 1, 2], n)
        best = List.fold(bids, 0, |prior, i|
            if bid_value(m, candidate(m, i)) > bid_value(m, candidate(m, prior)) { i } else { prior })
        value = bid_value(m, candidate(m, best))
        if value < 12 and can_pass(m) { 9 }
        else if value >= 21 { 6 + best }
        else { best }
    }
}

card_bot : Model -> U64
card_bot = |m| {
    cards = hand(m)
    indices = List.map_with_index(cards, |_c, i| i)
    legal_moves = List.keep_if(indices, |i| legal(cards, m.trump, m.lead, at(cards, i)))
    led = if m.lead == 0 { 4 } else { effective(m.lead, m.trump) }
    current = strength(m.best, m.trump, led)
    # Normal plays high. Hard protects a winning partner and spends the
    # cheapest winner when following. All but easy discard low.
    win = m.stage == "play" and (m.count == 0 or m.difficulty == 2 or m.taker % 2 != m.seat % 2)
    high = win and (m.difficulty == 2 or m.count == 0)
    winners = List.keep_if(legal_moves, |i| strength(at(cards, i), m.trump, led) > current)
    options = if win and List.len(winners) > 0 { winners } else { legal_moves }
    if m.difficulty == 1 { at(legal_moves, 0) }
    else {
        List.fold(options, at(options, 0), |prior, i| {
            a = strength(at(cards, prior), m.trump, led)
            b = strength(at(cards, i), m.trump, led)
            if high and b > a { i }
            else if !high and b < a { i }
            else { prior }
        })
    }
}

bot : Model -> U64
bot = |m| if m.stage == "order" or m.stage == "name" { bid_bot(m) } else { card_bot(m) }

cpu : Model -> Bool
cpu = |m| m.seat > m.humans and m.stage != "over"

# A committed decision is a single decimal digit. 0..5 select an item,
# 6..8 call alone and 9 passes. Selection and reveal are transient.
commit : Model, U64 -> Model
commit = |m, action| {
    bidding = m.stage == "order" or m.stage == "name"
    alone = action >= 6 and action < 9
    pos = if alone { action - 6 } else { action }
    saved = { ..m, journal: "${m.journal}${action.to_str()}" }
    if m.stage == "over" { m }
    else if action == 9 and can_pass(m) { pass_bid(saved) }
    else if pos >= choices(m) { m }
    else if bidding { call_bid(saved, pos, alone) }
    else if alone { m }
    else if m.stage == "discard" {
        pile = if pos == 5 { m.pile } else { swap_in(m.pile, (m.dealer - 1) * 5 + pos, m.up) }
        opening({ ..saved, pile: pile })
    } else {
        cards = hand(m)
        card = at(cards, pos)
        if legal(cards, m.trump, m.lead, card) { play_card(saved, card) } else { m }
    }
}

# One press runs every computer seat until a human is to act (or the
# match ends), so solo play is not a c-per-card chore. Each decision
# still journals its own digit, so saves replay exactly.
cpu_all : Model -> Model
cpu_all = |m| List.fold(List.repeat("", 64), m, |acc, _step|
    if cpu(acc) { commit(acc, bot(acc)) } else { acc })

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.stage == "over" {
        if key == "next" or key == "n" { init(m.seed + 1) } else { m }
    }
    else if key == "u" and m.journal == "" {
        humans = m.humans % 4 + 1
        { ..m, humans: humans, hidden: humans > 1 }
    }
    else if key == "v" and m.journal == "" { { ..m, difficulty: m.difficulty % 3 + 1 } }
    else if key == "b" { commit(m, bot(m)) }
    else if (key == "c" or key == "cpu") and cpu(m) { cpu_all(m) }
    else if cpu(m) { m }
    else if m.hidden { if key == "x" { { ..m, hidden: Bool.False } } else { m } }
    else if key == "a" or key == "d" or key == "<" or key == ">" or key == "left" or key == "right" {
        n = choices(m)
        pos = if key == "a" or key == "<" or key == "left" { (m.pos + n - 1) % n } else { (m.pos + 1) % n }
        { ..m, pos: pos }
    }
    else if key == "x" or key == "play" or key == "call" { commit(m, m.pos) }
    else if key == "z" or key == "pass" { commit(m, 9) }
    else if (key == "f" or key == "alone") and (m.stage == "order" or m.stage == "name") { commit(m, 6 + m.pos) }
    else { m }

rack : Model -> Str
rack = |m|
    if m.hidden or cpu(m) or m.stage == "over" { "Hand -" }
    else {
        labels = List.map_with_index(hand(m), |card, i| {
            legal_mark = if m.stage == "play" and legal(hand(m), m.trump, m.lead, card) { "*" } else { " " }
            if i == m.pos and (m.stage == "play" or m.stage == "discard") { "[${face(card)}]${legal_mark}" }
            else { " ${face(card)} ${legal_mark}" }
        })
        List.fold(labels, "Hand ", |line, label| "${line}${label}")
    }

prompt : Model -> Str
prompt = |m| {
    who = "P${m.seat.to_str()}"
    if m.stage == "over" { if m.p1 > m.p2 { "P1 + P3 win!  [Next] [Reset]" } else { "P2 + P4 win!  [Next] [Reset]" } }
    else if cpu(m) { "${who} CPU   [C cpu] runs to your turn" }
    else if m.hidden { "Pass to ${who}. X to reveal." }
    else if m.stage == "order" { "${who}   [X order ${suit(m.up % 4)}]   [Z pass]   hand value ${bid_value(m, m.up % 4).to_str()}\n[F alone]  (12+ usually calls, 21+ alone)" }
    else if m.stage == "name" {
        option = if can_pass(m) { "z pass" } else { "Dealer must call" }
        "${who}   [<][>] suit   [X call ${suit(candidate(m, m.pos))}]   hand value ${bid_value(m, candidate(m, m.pos)).to_str()}\n[F alone]  ${option}"
    }
    else if m.stage == "discard" { "${who}   [<][>] card   [X discard]" }
    else if legal(hand(m), m.trump, m.lead, at(hand(m), m.pos)) { "${who}   [<][>] card (* = legal)   [X play]" }
    else { "${who}   [<][>] follow ${suit(effective(m.lead, m.trump))} (* = legal)" }
}

view : Model -> Str
view = |m| {
    score = "EUCHRE    P1+3 ${m.p1.to_str()}    P2+4 ${m.p2.to_str()}"
    solo = if m.sleeping != 0 { " solo" } else { "" }
    contract = if m.maker == 0 { m.stage } else { "P${m.maker.to_str()}${solo}" }
    round = "Hand ${m.deals.to_str()}  ${contract}  Tricks ${m.odd.to_str()}-${m.even.to_str()}"
    detail = "Dealer P${m.dealer.to_str()}   Up ${face(m.up)}   Trump ${suit(m.trump)}"
    level = if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }
    setup = if m.journal == "" { "\nu humans ${m.humans.to_str()}   v CPU ${level}" } else { "" }
    "${score}\n${round}\n${detail}\n${m.report}\n${m.last}\nTable${m.table}\n${rack(m)}\n${prompt(m)}${setup}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

records : Model -> Str
records = |m| {
    score = if m.p1 > m.p2 { m.p1 } else { m.p2 }
    auto = if cpu(m) { "true" } else { "false" }
    summary = "Euchre Table ${m.outcome}, ${m.p1.to_str()} to ${m.p2.to_str()}"
    result = "{\"app_id\":\"euchre-table\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score.to_str()},\"outcome\":\"${m.outcome}\",\"summary\":\"${summary}\"}"
    "{\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"cpu\":${auto},\"stage\":\"${m.stage}\",\"deals\":${m.deals.to_str()},\"seat\":${m.seat.to_str()},\"p1\":${m.p1.to_str()},\"p2\":${m.p2.to_str()},\"p3\":${m.p1.to_str()},\"p4\":${m.p2.to_str()},\"score\":${score.to_str()},\"app_result\":${result}}"
}

# First to 10 takes at most 19 deals. Each allows 8 bids + 20 plays
# or 4 bids + 1 discard + 20 plays. At most 13 + 19 * 28 = 545 bytes.
snapshot : Model -> Str
snapshot = |m| {
    veil = if m.hidden { "1" } else { "0" }
    "EU${(m.seed + 1000000).to_str()}${m.humans.to_str()}${m.difficulty.to_str()}${m.pos.to_str()}${veil}${m.journal}"
}

number : List(U8), U64, U64 -> U64
number = |bytes, start, len|
    match U64.from_str(RocText.text_of(List.sublist(bytes, { start: start, len: len }))) {
        Ok(n) => n
        Err(_) => 99
    }

digit : U8 -> U64
digit = |byte| if byte >= 48 and byte <= 57 { byte.to_u64() - 48 } else { 99 }

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 13 or n > 545 {
        init(0)
    } else {
        humans = number(bytes, 9, 1)
        difficulty = number(bytes, 10, 1)
        pos = number(bytes, 11, 1)
        veil = number(bytes, 12, 1) == 1
        if humans < 1 or humans > 4 or difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            fresh = init(number(bytes, 2, 7))
            first = { ..fresh, humans: humans, difficulty: difficulty, hidden: humans > 1 }
            replay = List.fold(List.drop_first(bytes, 13), first, |m, byte| {
                action = digit(byte)
                if cpu(m) and action != bot(m) { m } else { commit(m, action) }
            })
            saved = { ..replay, pos: pos, hidden: veil }
            if (veil and !replay.hidden) or ((veil or cpu(replay)) and pos != 0)
                or pos >= choices(replay) or snapshot(saved) != text { init(0) }
            else { saved }
        }
    }
}

play : Model, Str -> Model
play = |start, keys| Tape.play(start, keys, |m, byte| update(m, 1, byte))

# Oracle: every shuffled card occurs once. Four suits, six ranks each.
expect List.all([0, 1, 104729, 999999], |seed| {
    deck = shuffle(seed)
    List.len(deck) == 24 and List.all(deck, |card|
        card >= 4 and card <= 27 and List.len(List.keep_if(deck, |x| x == card)) == 1)
})

# Oracle: right > left > ace > king > led ace > discarded ace.
expect List.all([0, 1, 2, 3], |trump| {
    left = 12 + (trump / 2) * 2 + (trump + 1) % 2
    led = (trump + 2) % 4
    effective(left, trump) == trump and strength(12 + trump, trump, led) == 29
    and strength(left, trump, led) == 28 and strength(24 + trump, trump, led) == 26
    and strength(20 + trump, trump, led) == 25 and strength(24 + led, trump, led) == 16
    and strength(24 + (led + 1) % 4, trump, led) == 6
})
expect !legal([13, 5], 0, 4, 5) and legal([13, 5], 0, 4, 13)
expect !legal([13, 5], 0, 5, 13) and legal([13, 6], 0, 5, 13)
expect !legal([12, 5], 0, 13, 5) and legal([12, 5], 0, 13, 12)
expect face(12) == "JH" and face(25) == "AD" and face(10) == "TC" and face(7) == "9S"

# Oracle: hotseat hand-off conceals the next hand until reveal.
expect {
    m = play(init(12), "uuu")
    next = play(m, "xz")
    m.humans == 4 and rack(m) == "Hand -" and rack(play(m, "x")) != "Hand -"
    and next.seat == 2 and next.hidden and play(next, "adzf") == next
    and restore(snapshot(next)) == next and play(next, "uv") == next
    and Str.contains(prompt(next), "P2") and layout(next, 80, 25) == view(next)
}
expect {
    second = play(init(0), "uuuxzxzxzxzx")
    forced = play(second, "zxzxzx")
    called = play(forced, "dx")
    second.stage == "name" and second.seat == 1 and forced.seat == 4
    and play(forced, "z") == forced and called.trump != called.up % 4
    and called.stage == "play" and called.seat == 1 and called.maker == 4
    and restore(snapshot(called)) == called
}
expect {
    picked = play(init(37), "uuuxxx")
    buried = play(picked, "ax")
    kept = play(picked, "x")
    picked.stage == "discard" and picked.seat == 4 and List.len(hand(picked)) == 6
    and List.len(hand(kept)) == 5 and at(kept.pile, 15) == picked.up
    and buried.pile == picked.pile and buried.stage == "play" and buried.seat == 1
    and restore(snapshot(play(picked, "a"))) == play(picked, "a")
}
expect {
    solo = play(init(37), "uuuxzxf")
    solo.maker == 2 and solo.sleeping == 4 and solo.stage == "play" and solo.seat == 1
    and next_seat(3, 4) == 1 and next_seat(4, 1) == 2
    and play(solo, "bbb").count == 0 and play(solo, "bbb").odd + play(solo, "bbb").even == 1
}

# Oracle: each seat holds exactly one card in this last trick. JD beats
# AH in hearts, JH beats JD and the fourth player must follow hearts.
expect {
    fresh = init(51)
    endgame = {
        ..fresh, humans: 4, stage: "play", maker: 3, trump: 0, odd: 2, even: 2,
        p1: 9, pile: [24, 0, 0, 0, 0, 13, 0, 0, 0, 0, 12, 0, 0, 0, 0, 4, 0, 0, 0, 0],
    }
    left = play(endgame, "xxx")
    right = play(left, "xx")
    won = play(right, "xx")
    left.taker == 2 and right.taker == 3 and right.count == 3
    and won.outcome == "p1" and won.p1 == 10 and won.p2 == 0
    and won.last == " 1:AH 2:JD 3:JH 4:9H > P3"
}

# Oracle: partnership scoring and game-ending awards.
expect {
    start = init(0)
    made = { ..start, maker: 1, odd: 3, even: 2, taker: 1 }
    swept = { ..made, odd: 5, even: 0 }
    loner = { ..swept, sleeping: 3, p1: 9 }
    failed = { ..swept, maker: 2, sleeping: 4 }
    lost = { ..made, even: 3, odd: 2, p2: 8, taker: 2 }
    settle(made).p1 == 1 and settle(made).dealer == 1 and settle(swept).p1 == 2
    and settle(loner).p1 == 13 and settle(loner).outcome == "p1"
    and settle(failed).p1 == 2 and settle(lost).outcome == "p2"
    and Str.contains(records(settle(lost)), "\"p4\":10")
}
expect {
    automatic = play(init(39), "x")
    cpu(automatic) and play(automatic, "adxfz") == automatic
    and List.len(Str.to_utf8(play(automatic, "b").journal)) == List.len(Str.to_utf8(automatic.journal)) + 1 and !cpu(play(automatic, "c"))
    and play(automatic, "c").stage == "play" and restore(snapshot(play(automatic, "c"))) == play(automatic, "c")
    and Str.contains(records(automatic), "\"cpu\":true") and Str.contains(wants(automatic), "requests")
}
expect {
    start = init(62)
    weak = { ..start, stage: "play", pile: [5, 17, 21, 25, 4], trump: 0, lead: 9, best: 9, count: 1, taker: 4 }
    hard = { ..weak, difficulty: 3 }
    card_bot({ ..weak, difficulty: 1 }) == 0 and card_bot(weak) == 3 and card_bot(hard) == 1
    and card_bot({ ..hard, taker: 3 }) == 0 and commit(hard, 4) == hard
}
expect play(init(42), "uvuvuvuvvv?c") == init(42)
# Aliases/buttons words, legal marks, bid value, next match after over.
expect {
    solo = play(init(0), "x")
    ran = update(solo, 1, "cpu")
    !cpu(ran) and ran.stage == "play" and Str.contains(view(init(0)), "[X order")
    and Str.contains(view(init(0)), "hand value")
}
expect {
    end = List.fold(List.repeat("b", 532), init(0), |m, key| update(m, 1, key))
    update(end, 1, "next") == init(1) and update(end, 1, "n") == init(1)
}
expect {
    passed = play(init(0), "uuuxzxzxzxz")
    snapshot(passed) == "EU100000042019999" and restore("EU100000042019999") == passed
    and passed.stage == "name" and rack(passed) == "Hand -" and !cpu(passed)
}
expect restore("EU10000002200?") == init(0) and restore("EU10000001201") == init(0)
expect restore("EU100000112509") == init(0) and restore("wrong") == init(0)
expect {
    checkpoint = play(init(89123), "uvxzxzxbxbbba")
    restore(snapshot(checkpoint)) == checkpoint and restore("${snapshot(checkpoint)}?") == init(0)
}
# The game must end by the mathematical limit. Replay rechecks every
# CPU decision, including forced bids, prepared discards and lone tricks.
expect {
    end = List.fold(List.repeat("b", 532), init(0), |m, key| update(m, 1, key))
    end.stage == "over" and (end.p1 >= 10 or end.p2 >= 10) and !cpu(end)
    and play(end, "bcxu") == end and update(end, 1, "reset") == init(0)
    and restore(snapshot(end)) == end and List.len(Str.to_utf8(snapshot(end))) <= 545
}
