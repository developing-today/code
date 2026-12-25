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
    last : Str, report : Str, outcome : Str, hint : Bool, note : U64,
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

# Invalid-input feedback codes. The note is shown in view only; it is
# never put in records, and it carries no card information.
note_text : U64 -> Str
note_text = |code|
    if code == 1 { "Unknown key. Use the buttons below." }
    else if code == 2 { "That card is not legal here - follow the led suit if you can (* = legal)." }
    else if code == 3 { "The dealer must call - passing is not allowed now." }
    else if code == 4 { "Alone is only available while bidding." }
    else if code == 5 { "CPU seat to act - press C to run to your turn." }
    else if code == 6 { "Hand hidden for the handoff - press X to reveal first." }
    else if code == 7 { "Humans and CPU level lock after the first decision." }
    else if code == 8 { "Nothing to undo yet." }
    else if code == 9 { "Undid the last human decision (and any CPU replies after it)." }
    else if code == 10 { "Match over - Next/rematch for a fresh match, Reset to replay this seed, Undo to reopen." }
    else if code == 11 { "Next/rematch is available after the match ends." }
    else if code == 12 { "Pass is only available while bidding." }
    else if code == 13 { "Your turn - the CPU has no seat to run right now." }
    else if code == 14 { "Nothing to select while ordering - X orders the upcard, Z passes, F goes alone." }
    else { "" }

# A successful commit always appends one journal digit; a rejected one
# returns the model untouched, which is how feedback is detected.
try_commit : Model, U64, U64 -> Model
try_commit = |m, action, code| {
    result = commit(m, action)
    if result.journal != m.journal { { ..result, note: 0 } } else { { ..m, note: code } }
}

# Undo replays the journal truncated to just before the last decision
# made at a human seat, dropping that decision and every CPU reply
# after it. The reopened hand is hidden again in hotseat play, so the
# person pressing Undo cannot peek at the previous player's cards.
undo : Model -> Model
undo = |m| {
    fresh = { ..init(m.seed), humans: m.humans, difficulty: m.difficulty, hidden: m.humans > 1 }
    scanned = List.fold(Str.to_utf8(m.journal), { model: fresh, keep: 0, idx: 0, found: Bool.False }, |acc, byte| {
        keep = if cpu(acc.model) { acc.keep } else { acc.idx }
        found = acc.found or !cpu(acc.model)
        { model: commit(acc.model, digit(byte)), keep: keep, idx: acc.idx + 1, found: found }
    })
    if !scanned.found {
        { ..m, note: 8 }
    } else {
        kept = RocText.text_of(List.take_first(Str.to_utf8(m.journal), scanned.keep))
        replayed = List.fold(Str.to_utf8(kept), fresh, |acc, byte| commit(acc, digit(byte)))
        { ..replayed, hint: m.hint, note: 9, hidden: m.humans > 1 and replayed.stage != "over" }
    }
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
    hint: Bool.False, note: 0,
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


# Reset/next keep the chosen setup (humans, CPU level, hint) instead
# of silently dropping back to one human on Normal.
restart : Model, U64 -> Model
restart = |m, seed| {
    ..init(seed), humans: m.humans, difficulty: m.difficulty,
    hint: m.hint, hidden: m.humans > 1,
}

# Every declared label works verbatim: the bracketed Buttons row
# ("[X order]", "[C cpu]", "[Hint]"), the bare label ("X order"),
# the word ("pass"), and upper/lower case forms all reach the same
# action in text and terminal hosts alike.
update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" or key == "Reset" or key == "RESET" or key == "[Reset]" { restart(m, m.seed) }
    else if key == "h" or key == "H" or key == "hint" or key == "Hint" or key == "HINT" or key == "[Hint]" {
        { ..m, hint: !m.hint, note: 0 }
    }
    else if key == "w" or key == "W" or key == "undo" or key == "Undo" or key == "UNDO" or key == "[Undo]" { undo(m) }
    else if m.stage == "over" {
        if key == "next" or key == "n" or key == "N" or key == "Next" or key == "NEXT" or key == "[Next]"
            or key == "rematch" or key == "Rematch" or key == "REMATCH" or key == "[Rematch]" { restart(m, m.seed + 1) }
        else { { ..m, note: 10 } }
    }
    else if key == "u" or key == "U" or key == "humans" or key == "Humans" or key == "HUMANS"
        or key == "U humans" or key == "[U humans]" {
        if m.journal == "" {
            humans = m.humans % 4 + 1
            { ..m, humans: humans, hidden: humans > 1, note: 0 }
        } else { { ..m, note: 7 } }
    }
    else if key == "v" or key == "V" or key == "difficulty" or key == "Difficulty" or key == "DIFFICULTY"
        or key == "V cpu" or key == "[V cpu]" {
        if m.journal == "" { { ..m, difficulty: m.difficulty % 3 + 1, note: 0 } }
        else { { ..m, note: 7 } }
    }
    else if key == "b" or key == "B" {
        # Practice shortcut must not act for a hidden hotseat hand.
        if m.hidden { { ..m, note: 6 } } else { { ..commit(m, bot(m)), note: 0 } }
    }
    else if m.hidden {
        if key == "x" or key == "X" or key == "reveal" or key == "Reveal" or key == "REVEAL"
            or key == "X reveal" or key == "[X reveal]" {
            { ..m, hidden: Bool.False, note: 0 }
        } else { { ..m, note: 6 } }
    }
    else if key == "c" or key == "C" or key == "cpu" or key == "Cpu" or key == "CPU"
        or key == "C cpu" or key == "[C cpu]" {
        if cpu(m) { { ..cpu_all(m), note: 0 } } else { { ..m, note: 13 } }
    }
    else if cpu(m) { { ..m, note: 5 } }
    else if key == "a" or key == "d" or key == "A" or key == "D" or key == "<" or key == ">"
        or key == "[<]" or key == "[>]"
        or key == "left" or key == "right" or key == "Left" or key == "Right"
        or key == "LEFT" or key == "RIGHT" {
        if m.stage == "order" { { ..m, note: 14 } }
        else {
            n = choices(m)
            pos = if key == "a" or key == "A" or key == "<" or key == "[<]"
                or key == "left" or key == "Left" or key == "LEFT" {
                (m.pos + n - 1) % n
            } else { (m.pos + 1) % n }
            { ..m, pos: pos, note: 0 }
        }
    }
    else if key == "x" or key == "X" or key == "play" or key == "Play" or key == "PLAY"
        or key == "call" or key == "Call" or key == "CALL"
        or key == "X order" or key == "[X order]" or key == "X call" or key == "[X call]"
        or key == "X discard" or key == "[X discard]" or key == "X play" or key == "[X play]"
        or key == "X reveal" or key == "[X reveal]" {
        try_commit(m, m.pos, 2)
    }
    else if key == "z" or key == "Z" or key == "pass" or key == "Pass" or key == "PASS"
        or key == "Z pass" or key == "[Z pass]" {
        try_commit(m, 9, if m.stage == "order" or m.stage == "name" { 3 } else { 12 })
    }
    else if key == "f" or key == "F" or key == "alone" or key == "Alone" or key == "ALONE"
        or key == "F alone" or key == "[F alone]" {
        if m.stage == "order" or m.stage == "name" { try_commit(m, 6 + m.pos, 4) }
        else { { ..m, note: 4 } }
    }
    else if key == "next" or key == "n" or key == "N" or key == "Next" or key == "NEXT" or key == "[Next]"
        or key == "rematch" or key == "Rematch" or key == "REMATCH" or key == "[Rematch]" {
        { ..m, note: 11 }
    }
    else { { ..m, note: 1 } }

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
    else if m.stage == "order" { "${who}   [X order] ${suit(m.up % 4)}   [Z pass]   hand value ${bid_value(m, m.up % 4).to_str()}\n[F alone]  (12+ usually calls, 21+ alone)" }
    else if m.stage == "name" {
        option = if can_pass(m) { "z pass" } else { "Dealer must call" }
        "${who}   [<][>] suit   [X call] ${suit(candidate(m, m.pos))}   hand value ${bid_value(m, candidate(m, m.pos)).to_str()}\n[F alone]  ${option}"
    }
    else if m.stage == "discard" { "${who}   [<][>] card   [X discard]" }
    else if legal(hand(m), m.trump, m.lead, at(hand(m), m.pos)) { "${who}   [<][>] card (* = legal)   [X play]" }
    else { "${who}   [<][>] follow ${suit(effective(m.lead, m.trump))} (* = legal)" }
}


# Match-point danger only; the hand-level danger text is in goal_line.
danger : Model -> Bool
danger = |m| m.p1 >= 9 or m.p2 >= 9

goal_line : Model -> Str
goal_line = |m| {
    need1 = if m.p1 >= 10 { 0 } else { 10 - m.p1 }
    need2 = if m.p2 >= 10 { 0 } else { 10 - m.p2 }
    leader =
        if m.p1 > m.p2 { "P1+3 leads by ${(m.p1 - m.p2).to_str()}" }
        else if m.p2 > m.p1 { "P2+4 leads by ${(m.p2 - m.p1).to_str()}" }
        else { "tied" }
    match_suffix =
        if m.stage == "over" { " | goal reached" }
        else if m.p1 >= 9 and m.p2 >= 9 { " | DANGER: both partnerships at match point" }
        else if m.p1 >= 9 { " | DANGER: P1+3 at match point, any score wins" }
        else if m.p2 >= 9 { " | DANGER: P2+4 at match point, any score wins" }
        else { "" }
    maker_tricks = if m.maker % 2 == 1 { m.odd } else { m.even }
    defender_tricks = if m.maker % 2 == 1 { m.even } else { m.odd }
    hand_suffix =
        if m.stage == "over" or m.maker == 0 { "" }
        else if defender_tricks == 2 { " | DANGER: defenders have 2 tricks, one more euchres the call" }
        else if m.sleeping != 0 and maker_tricks == 4 { " | lone march live: one more trick scores 4" }
        else if maker_tricks == 2 { " | makers have 2 tricks, one more makes the call" }
        else if maker_tricks == 4 { " | march live: one more trick scores 2" }
        else { "" }
    "Goal first to 10 | ${leader} | P1+3 needs ${need1.to_str()}, P2+4 needs ${need2.to_str()}${match_suffix}${hand_suffix}"
}

# Private hint for the seat on turn. It is computed only for a revealed
# human seat, from that seat's own cards plus the public table (the
# Hard bot logic); for a hidden handoff or a CPU seat no suggestion is
# computed or shown, so another seat's hand cannot leak through it.
# The hint text never enters records or the snapshot.
hint_line : Model -> Str
hint_line = |m|
    if !m.hint { "" }
    else if m.stage == "over" { "\nHint: match over - Next/rematch deals a fresh match, Undo reopens the last decision." }
    else if m.hidden { "\nHint: hidden until P${m.seat.to_str()} reveals - private to the seat on turn." }
    else if cpu(m) { "\nHint: CPU seat to act - no hint is shown for another seat. Press C." }
    else {
        action = bot({ ..m, difficulty: 3 })
        who = "P${m.seat.to_str()}"
        if action == 9 {
            "\nHint for ${who} only: pass - this hand is below the usual call line (12+ calls, 21+ alone)."
        } else if m.stage == "order" or m.stage == "name" {
            alone = if action >= 6 { " alone" } else { "" }
            pos = if action >= 6 { action - 6 } else { action }
            value = bid_value({ ..m, difficulty: 3 }, candidate(m, pos))
            "\nHint for ${who} only: call ${suit(candidate(m, pos))}${alone} - hand value ${value.to_str()} (12+ calls, 21+ alone)."
        } else if m.stage == "discard" {
            "\nHint for ${who} only: discard ${face(at(hand(m), action))} - keep trump, bowers and outside aces."
        } else {
            card = at(hand(m), action)
            led = if m.lead == 0 { 4 } else { effective(m.lead, m.trump) }
            reason =
                if m.count == 0 { "lead it" }
                else if strength(card, m.trump, led) > strength(m.best, m.trump, led) {
                    "it currently wins the trick"
                } else if m.taker % 2 == m.seat % 2 { "partner is winning, so shed low" }
                else { "it does not spend a winner on this trick" }
            "\nHint for ${who} only: play ${face(card)} - ${reason}."
        }
    }

# End-of-match grade by winning margin; a solo loss grades F.
grade_line : Model -> Str
grade_line = |m|
    if m.stage != "over" { "" }
    else {
        margin = if m.p1 > m.p2 { m.p1 - m.p2 } else { m.p2 - m.p1 }
        grade =
            if m.humans == 1 and m.p2 > m.p1 { "F" }
            else if margin >= 8 { "S" }
            else if margin >= 5 { "A" }
            else if margin >= 3 { "B" }
            else { "C" }
        winner = if m.p1 > m.p2 { "P1+3 won" } else { "P2+4 won" }
        deals_word = if m.deals == 1 { "deal" } else { "deals" }
        "\nGrade ${grade} - ${winner} by ${margin.to_str()} in ${m.deals.to_str()} ${deals_word}. Next/rematch or Reset to play again."
    }

buttons : Model -> Str
buttons = |m| {
    setup = if m.journal == "" and m.stage != "over" and !cpu(m) { "[U humans] [V cpu] " } else { "" }
    if m.stage == "over" { "Buttons: [Next] [Rematch] [Reset] [Undo] [Hint]" }
    else if cpu(m) { "Buttons: [C cpu] [Hint] [Undo] [Reset]" }
    else if m.hidden { "Buttons: ${setup}[X reveal] [Hint] [Undo] [Reset]" }
    else if m.stage == "order" { "Buttons: ${setup}[X order] [Z pass] [F alone] [Hint] [Undo] [Reset]" }
    else if m.stage == "name" {
        if can_pass(m) { "Buttons: [<] [>] [X call] [Z pass] [F alone] [Hint] [Undo] [Reset]" }
        else { "Buttons: [<] [>] [X call] [F alone] [Hint] [Undo] [Reset]" }
    }
    else if m.stage == "discard" { "Buttons: [<] [>] [X discard] [Hint] [Undo] [Reset]" }
    else { "Buttons: [<] [>] [X play] [Hint] [Undo] [Reset]" }
}

view : Model -> Str
view = |m| {
    score = "EUCHRE    P1+3 ${m.p1.to_str()}    P2+4 ${m.p2.to_str()}"
    solo = if m.sleeping != 0 { " solo" } else { "" }
    contract = if m.maker == 0 { m.stage } else { "P${m.maker.to_str()}${solo}" }
    round = "Hand ${m.deals.to_str()}  ${contract}  Tricks ${m.odd.to_str()}-${m.even.to_str()}"
    detail = "Dealer P${m.dealer.to_str()}   Up ${face(m.up)}   Trump ${suit(m.trump)}"
    level = if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }
    setup = if m.journal == "" and m.stage != "over" and !cpu(m) { "\n[U humans] ${m.humans.to_str()}   [V cpu] ${level}" } else { "" }
    note_line = if m.note == 0 { "" } else { "\n! ${note_text(m.note)}" }
    "${score}\n${goal_line(m)}\n${round}\n${detail}\n${m.report}\n${m.last}\nTable${m.table}\n${rack(m)}\n${prompt(m)}${grade_line(m)}${hint_line(m)}${note_line}\n${buttons(m)}${setup}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

records : Model -> Str
records = |m| {
    score = if m.p1 > m.p2 { m.p1 } else { m.p2 }
    auto = if cpu(m) { "true" } else { "false" }
    leader = if m.p1 > m.p2 { "p1" } else if m.p2 > m.p1 { "p2" } else { "tied" }
    danger_flag = if danger(m) { "true" } else { "false" }
    summary = "Euchre Table ${m.outcome}, ${m.p1.to_str()} to ${m.p2.to_str()}"
    result = "{\"app_id\":\"euchre-table\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score.to_str()},\"outcome\":\"${m.outcome}\",\"summary\":\"${summary}\"}"
    "{\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"cpu\":${auto},\"stage\":\"${m.stage}\",\"deals\":${m.deals.to_str()},\"seat\":${m.seat.to_str()},\"p1\":${m.p1.to_str()},\"p2\":${m.p2.to_str()},\"p3\":${m.p1.to_str()},\"p4\":${m.p2.to_str()},\"score\":${score.to_str()},\"goal\":10,\"leader\":\"${leader}\",\"danger\":${danger_flag},\"app_result\":${result}}"
}

# First to 10 takes at most 19 deals. Each allows 8 bids + 20 plays
# or 4 bids + 1 discard + 20 plays: 13 + 19 * 28 = 545 bytes in the
# legacy form. The optional hint/note suffix adds at most 4 bytes and
# is omitted entirely when the hint is off and there is no note, so
# legacy snapshots are byte-identical and restore unchanged.
snapshot : Model -> Str
snapshot = |m| {
    veil = if m.hidden { "1" } else { "0" }
    base = "EU${(m.seed + 1000000).to_str()}${m.humans.to_str()}${m.difficulty.to_str()}${m.pos.to_str()}${veil}${m.journal}"
    if !m.hint and m.note == 0 {
        base
    } else {
        hint_flag = if m.hint { "1" } else { "0" }
        "${base}|${hint_flag}${m.note.to_str()}"
    }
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
    if n < 13 or n > 549 {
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
            folded = List.fold(List.drop_first(bytes, 13), { model: first, done: Bool.False }, |acc, byte|
                if acc.done or byte == 124 { { model: acc.model, done: Bool.True } }
                else {
                    action = digit(byte)
                    next = if cpu(acc.model) and action != bot(acc.model) { acc.model }
                        else { commit(acc.model, action) }
                    { model: next, done: Bool.False }
                })
            replay = folded.model
            # Suffix after the journal: "|" + hint digit + note code.
            # Absent in legacy saves. The snapshot round-trip check
            # below rejects non-canonical suffixes such as "|00".
            tail = List.fold(List.drop_first(bytes, 13), { seen: Bool.False, text: "" }, |acc, byte|
                if acc.seen { { seen: Bool.True, text: "${acc.text}${RocText.text_of([byte])}" } }
                else if byte == 124 { { seen: Bool.True, text: "" } }
                else { acc })
            tail_bytes = Str.to_utf8(tail.text)
            hint_flag = tail.seen and number(tail_bytes, 0, 1) == 1
            note_code =
                if tail.seen and List.len(tail_bytes) > 1 {
                    number(tail_bytes, 1, List.len(tail_bytes) - 1)
                } else if tail.seen { 99 } else { 0 }
            saved = { ..replay, pos: pos, hidden: veil, hint: hint_flag, note: note_code }
            if (veil and !replay.hidden) or ((veil or cpu(replay)) and pos != 0)
                or pos >= choices(replay) or note_code > 14
                or (tail.seen and (List.len(tail_bytes) < 2 or List.len(tail_bytes) > 3
                    or number(tail_bytes, 0, 1) > 1))
                or snapshot(saved) != text { init(0) }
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
    and next.seat == 2 and next.hidden and { ..play(next, "adzf"), note: 0 } == next
    and play(next, "adzf").note == 6 and restore(snapshot(next)) == next
    and { ..play(next, "uv"), note: 0 } == next and play(next, "uv").note == 7
    and Str.contains(prompt(next), "P2") and layout(next, 80, 25) == view(next)
}
expect {
    second = play(init(0), "uuuxzxzxzxzx")
    forced = play(second, "zxzxzx")
    called = play(forced, "dx")
    second.stage == "name" and second.seat == 1 and forced.seat == 4
    and { ..play(forced, "z"), note: 0 } == forced and play(forced, "z").note == 3
    and called.trump != called.up % 4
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
    and play(solo, "xbxbxb").count == 0 and play(solo, "xbxbxb").odd + play(solo, "xbxbxb").even == 1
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
    cpu(automatic) and { ..play(automatic, "adxfz"), note: 0 } == automatic
    and play(automatic, "adxfz").note == 5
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
expect { ..play(init(42), "uvuvuvuvvv?c"), note: 0 } == init(42)
    and play(init(42), "uvuvuvuvvv?c").note == 13 and play(init(42), "?").note == 1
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
# The match ends well before press 532, so the trailing "b" presses land
# on the over stage and leave note 10 on `end` itself; core-state
# equality therefore normalizes the note on both sides. The snapshot
# carries the "|010" suffix, so its cap is the 549-byte suffixed cap;
# the note-free legacy form keeps the 545-byte cap.
expect {
    end = List.fold(List.repeat("b", 532), init(0), |m, key| update(m, 1, key))
    end.stage == "over" and (end.p1 >= 10 or end.p2 >= 10) and !cpu(end) and end.note == 10
    and { ..play(end, "bcxu"), note: 0 } == { ..end, note: 0 } and play(end, "bcxu").note == 10
    and update(end, 1, "reset") == init(0) and update(end, 1, "rematch") == init(1)
    and restore(snapshot(end)) == end and List.len(Str.to_utf8(snapshot(end))) <= 549
    and List.len(Str.to_utf8(snapshot({ ..end, note: 0 }))) <= 545
}

# Oracle: goal/leader/DANGER line and declared button row.
expect {
    start = init(0)
    danger_game = { ..start, p1: 9, p2: 7, maker: 2, odd: 2, even: 0, stage: "play" }
    Str.contains(view(start), "Goal first to 10 | tied | P1+3 needs 10, P2+4 needs 10")
    and Str.contains(view(danger_game), "P1+3 leads by 2")
    and Str.contains(view(danger_game), "DANGER: P1+3 at match point")
    and Str.contains(view(danger_game), "one more euchres the call")
    and Str.contains(view(start), "Buttons: [U humans] [V cpu] [X order] [Z pass] [F alone] [Hint] [Undo] [Reset]")
    and Str.contains(records(danger_game), "\"leader\":\"p1\"")
    and Str.contains(records(danger_game), "\"danger\":true")
    and Str.contains(records(start), "\"leader\":\"tied\"")
}

# Oracle: the hint is private to the revealed human seat on turn. A
# hidden handoff and a CPU seat get a suppression line with no card
# suggestion, and records never carry the hint or a hand.
expect {
    revealed = update(init(0), 1, "hint")
    hotseat = play(init(12), "uuuxz")
    hidden_hint = update(hotseat, 1, "h")
    cpu_turn = play(init(39), "x")
    cpu_hint = update(cpu_turn, 1, "Hint")
    Str.contains(view(revealed), "Hint for P1 only:")
    and Str.contains(view(hidden_hint), "Hint: hidden until P2 reveals")
    and !Str.contains(view(hidden_hint), "Hint for P2 only:")
    and rack(hidden_hint) == "Hand -"
    and Str.contains(view(cpu_hint), "no hint is shown for another seat")
    and !Str.contains(view(cpu_hint), "Hint for P")
    and !Str.contains(records(revealed), "Hint")
    and !Str.contains(records(hidden_hint), "Hint")
    and restore(snapshot(revealed)) == revealed
    and restore("EU100000042019999|00") == init(0)
    and restore("EU100000042019999|099") == init(0)
}

# Oracle: undo drops the last human decision plus CPU replies, hides
# the reopened hotseat hand, and can reopen a finished match. Hotseat
# keys: uuu = 4 humans, x reveal P1, z P1 passes, x reveal P2, x P2
# orders (journal "90", dealer to discard); undo drops P2's order and
# reopens P2's hand hidden, journal back to "9".
expect {
    ordered = play(init(39), "x")
    ran = play(ordered, "c")
    undone = update(ran, 1, "undo")
    hotseat = play(init(12), "uuuxzxx")
    hot_undone = update(hotseat, 1, "w")
    end = List.fold(List.repeat("b", 532), init(0), |m, key| update(m, 1, key))
    reopened = update(end, 1, "Undo")
    undone.journal == "" and undone.seat == 1 and undone.stage == "order" and undone.note == 9
    and restore(snapshot(undone)) == undone
    and update(init(0), 1, "undo").note == 8
    and hot_undone.seat == 2 and hot_undone.journal == "9" and hot_undone.hidden and rack(hot_undone) == "Hand -"
    and reopened.stage != "over" and List.len(Str.to_utf8(reopened.journal)) < List.len(Str.to_utf8(end.journal))
    and update(end, 1, "next") == init(1)
}

# Oracle: invalid input explains itself without changing the game;
# next/rematch mid-match and alone/pass out of phase are rejected.
expect {
    start = init(0)
    playing = play(start, "xc")
    update(start, 1, "next").note == 11 and update(start, 1, "rematch").note == 11
    and update(playing, 1, "alone").note == 4 and update(playing, 1, "pass").note == 12
    and update(playing, 1, "cpu").note == 13
    and { ..update(playing, 1, "alone"), note: 0 } == playing
    and Str.contains(view(update(start, 1, "?")), "! Unknown key")
}

# Oracle: declared labels work verbatim (bracketed, bare, capitalized),
# setup is a declared button row before the first decision, the
# practice shortcut and CPU key cannot act on a hidden hotseat hand,
# and selecting while ordering explains itself (note 14 round-trips).
expect {
    start = init(0)
    setup = update(update(start, 1, "[U humans]"), 1, "[V cpu]")
    hotseat = play(init(12), "uuuxz")
    cpu_turn = play(init(39), "x")
    playing = play(start, "xc")
    setup.humans == 2 and setup.difficulty == 3 and setup.hidden
    and !update(setup, 1, "[X reveal]").hidden
    and update(start, 1, "X order") == update(start, 1, "x")
    and update(start, 1, "[Z pass]") == update(start, 1, "z")
    and update(start, 1, "F alone") == update(start, 1, "f")
    and update(cpu_turn, 1, "[C cpu]") == update(cpu_turn, 1, "c")
    and update(playing, 1, "PLAY") == update(playing, 1, "x")
    and update(playing, 1, "PASS").note == 12 and update(playing, 1, "ALONE").note == 4
    and Str.contains(view(update(start, 1, "[Hint]")), "Hint for P1 only:")
    and update(start, 1, "N").note == 11 and update(start, 1, "[Next]").note == 11
    and update(start, 1, "REMATCH").note == 11
    and update(start, 1, "a").note == 14
    and { ..update(start, 1, "a"), note: 0 } == start
    and restore(snapshot(update(start, 1, "a"))) == update(start, 1, "a")
    and hotseat.hidden and update(hotseat, 1, "b").note == 6
    and update(hotseat, 1, "b").journal == hotseat.journal
    and update(hotseat, 1, "c").note == 6
    and !update(hotseat, 1, "REVEAL").hidden
}

# Oracle: solo win and solo loss both played to completion (last
# trick, CPU replies via c), graded, and Next/Reset keep the setup.
expect {
    fresh = init(51)
    won = play({
        ..fresh, difficulty: 3, hint: Bool.True, stage: "play", maker: 1, trump: 0,
        odd: 2, even: 2, p1: 9,
        pile: [12, 0, 0, 0, 0, 4, 0, 0, 0, 0, 24, 0, 0, 0, 0, 13, 0, 0, 0, 0],
    }, "xc")
    lost = play({
        ..fresh, difficulty: 3, hint: Bool.True, stage: "play", maker: 2, trump: 0,
        odd: 2, even: 2, p2: 9,
        pile: [4, 0, 0, 0, 0, 12, 0, 0, 0, 0, 24, 0, 0, 0, 0, 13, 0, 0, 0, 0],
    }, "xc")
    rematch = update(won, 1, "[Rematch]")
    reset_hot = update({ ..won, humans: 4 }, 1, "[Reset]")
    won.stage == "over" and won.outcome == "p1" and won.p1 == 10
    and Str.contains(view(won), "Grade S - P1+3 won by 10")
    and lost.stage == "over" and lost.outcome == "p2" and lost.p2 == 10
    and Str.contains(view(lost), "Grade F - P2+4 won by 10")
    and Str.contains(records(lost), "\"outcome\":\"p2\"")
    and rematch.seed == won.seed + 1 and rematch.stage == "order"
    and rematch.humans == 1 and rematch.difficulty == 3 and rematch.hint
    and rematch.p1 == 0 and rematch.p2 == 0
    and update(lost, 1, "next").difficulty == 3 and update(lost, 1, "next").hint
    and reset_hot.seed == won.seed and reset_hot.humans == 4 and reset_hot.hidden
    and reset_hot.difficulty == 3 and reset_hot.hint
}
