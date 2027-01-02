# Euchre Table. Four seats in clockwise order, partners two seats apart.
# Cards are rank * 4 + suit. Ranks 1..6 are 9 T J Q K A. The adjacent
# suits within each pair share a colour. Zero marks a vacated slot.
import lib.RocText
import kit.Tape
import primitives.Cohort

Model : {
    seed : U64, humans : U64, difficulty : U64, journal : Str,
    seat : U64, dealer : U64, stage : Str, hidden : Bool, pos : U64,
    pile : List(U64), up : U64, trump : U64, maker : U64, sleeping : U64,
    lead : U64, best : U64, taker : U64, table : Str, count : U64,
    odd : U64, even : U64, p1 : U64, p2 : U64, deals : U64,
    last : Str, report : Str, outcome : Str, hint : Bool, note : U64,
    undos : U64, assists : U64,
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
    else if code == 10 { "Match over - Next/rematch for a fresh match, or Reset for a new deal. Undo cannot reopen it." }
    else if code == 11 { "Next/rematch is available after the match ends." }
    else if code == 12 { "Pass is only available while bidding." }
    else if code == 13 { "Your turn - the CPU has no seat to run right now." }
    else if code == 14 { "Nothing to select while ordering - X orders the upcard, Z passes, F goes alone." }
    else if code == 15 { "No assists left (6 per match) - hint and auto are capped; play this one yourself." }
    else if code == 16 { "No undos left (3 per match)." }
    else if code == 17 { "Hint is private to the revealed human seat on turn - reveal or run the CPU first, then press Hint." }
    else { "" }

# A successful commit always appends one journal digit; a rejected one
# returns the model untouched, which is how feedback is detected.
try_commit : Model, U64, U64 -> Model
try_commit = |m, action, code| {
    result = commit(m, action)
    if result.journal != m.journal { { ..result, note: 0 } } else { { ..m, note: code } }
}

# Undo (capped at 3 per match, never after the match ends) replays
# the journal truncated to just before the last decision
# made at a human seat, dropping that decision and every CPU reply
# after it. The reopened hand is hidden again in hotseat play, so the
# person pressing Undo cannot peek at the previous player's cards.
undo : Model -> Model
undo = |m|
    if m.undos >= 3 { { ..m, note: 16 } } else {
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
            # Assists stay spent and the undo itself counts, so undo can
            # never refund help or re-unlock the setup toggles.
            { ..replayed, hint: Bool.False, note: 9, hidden: m.humans > 1 and replayed.stage != "over",
                undos: m.undos + 1, assists: m.assists }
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
    hint: Bool.False, note: 0, undos: 0, assists: 0,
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
    saved = { ..m, journal: "${m.journal}${action.to_str()}", hint: Bool.False }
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


# Reset/next/rematch keep the chosen setup (humans, CPU level) instead
# of silently dropping back to one human on Normal, but every restart
# moves to a fresh deal sequence - no replaying a memorised shoe -
# and hint/assist/undo budgets start over with the new match.
restart : Model, U64 -> Model
restart = |m, seed| {
    ..init(seed), humans: m.humans, difficulty: m.difficulty,
    hidden: m.humans > 1,
}

# Next escalates: a P1+3 win with a CPU seat in the match raises the
# CPU level (to Hard at most) on the next seed. Rematch keeps the
# level on the next seed; Reset jumps the seed for a fresh shoe.
restart_next : Model -> Model
restart_next = |m| {
    level = if m.p1 > m.p2 and m.humans < 4 and m.difficulty < 3 { m.difficulty + 1 } else { m.difficulty }
    { ..restart(m, m.seed + 1), difficulty: level }
}

# Case canonicalisation: every command is matched lowercased, so
# "[X order]", "x order", "X ORDER" and "ReVeAl" are the same key.
# Anything else (extra words, stray spaces) stays unknown and loud.
lowered : Str -> Str
lowered = |key| RocText.text_of(List.map(Str.to_utf8(key), |byte|
    if byte >= 65 and byte <= 90 { byte + 32 } else { byte }))

# Every declared label works verbatim: the bracketed Buttons row
# ("[X order]", "[C cpu]", "[Hint]"), the bare label ("X order"),
# the word ("pass"), and any capitalisation all reach the same
# action in text and terminal hosts alike (see lowered).
# Help is capped and one-shot: turning the hint on or letting the
# computer act for a human seat (b / [B auto]) spends one of 6
# assists per match, and a committed decision switches the hint
# back off. Stepping a CPU seat with b is free, like c.
id_cohort_spec : Model -> Cohort.Spec
id_cohort_spec = |m|
    Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else if m.difficulty == 3 { "hard" } else { "insane" })

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => {
                next_d = if d == "easy" { 1 } else if d == "normal" { 2 } else if d == "hard" { 3 } else { 4 }
                { ..m, difficulty: next_d }
            }
            Err(_) => id_cohort_base_update(m, pid, raw)
        }
    } else {
        id_cohort_base_update(m, pid, raw)
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, _pid, key| {
    k = lowered(key)
    if k == "reset" or k == "[reset]" { restart(m, m.seed + 7919) }
    else if m.stage == "over" {
        if k == "next" or k == "n" or k == "[next]" { restart_next(m) }
        else if k == "rematch" or k == "[rematch]" { restart(m, m.seed + 1) }
        else { { ..m, note: 10 } }
    }
    else if k == "h" or k == "hint" or k == "[hint]" {
        if m.hint { { ..m, hint: Bool.False, note: 0 } }
        else if m.hidden or cpu(m) { { ..m, note: 17 } }
        else if m.assists >= 6 { { ..m, note: 15 } }
        else { { ..m, hint: Bool.True, assists: m.assists + 1, note: 0 } }
    }
    else if k == "w" or k == "undo" or k == "[undo]" { undo(m) }
    else if k == "next" or k == "n" or k == "[next]" or k == "rematch" or k == "[rematch]" {
        { ..m, note: 11 }
    }
    else if k == "u" or k == "humans" or k == "u humans" or k == "[u humans]" {
        # Locked once any decision has ever been made: undoing back
        # to an empty journal must not re-open the setup toggles.
        if m.journal == "" and m.undos == 0 {
            humans = m.humans % 4 + 1
            { ..m, humans: humans, hidden: humans > 1, note: 0 }
        } else { { ..m, note: 7 } }
    }
    else if k == "v" or k == "difficulty" or k == "v cpu" or k == "[v cpu]" {
        if m.journal == "" and m.undos == 0 { { ..m, difficulty: m.difficulty % 3 + 1, note: 0 } }
        else { { ..m, note: 7 } }
    }
    else if k == "b" or k == "auto" or k == "[b auto]" {
        # Practice shortcut must not act for a hidden hotseat hand,
        # and acting for a human seat spends an assist.
        if m.hidden { { ..m, note: 6 } }
        else if cpu(m) { { ..commit(m, bot(m)), note: 0 } }
        else if m.assists >= 6 { { ..m, note: 15 } }
        else { { ..commit(m, bot(m)), assists: m.assists + 1, note: 0 } }
    }
    else if m.hidden {
        if k == "x" or k == "reveal" or k == "x reveal" or k == "[x reveal]" {
            { ..m, hidden: Bool.False, note: 0 }
        } else { { ..m, note: 6 } }
    }
    else if k == "c" or k == "cpu" or k == "c cpu" or k == "[c cpu]" {
        if cpu(m) { { ..cpu_all(m), note: 0 } } else { { ..m, note: 13 } }
    }
    else if cpu(m) { { ..m, note: 5 } }
    else if k == "a" or k == "d" or k == "<" or k == ">" or k == "[<]" or k == "[>]"
        or k == "left" or k == "right" {
        if m.stage == "order" { { ..m, note: 14 } }
        else {
            n = choices(m)
            pos = if k == "a" or k == "<" or k == "[<]" or k == "left" {
                (m.pos + n - 1) % n
            } else { (m.pos + 1) % n }
            { ..m, pos: pos, note: 0 }
        }
    }
    else if k == "x" or k == "play" or k == "call" or k == "x order" or k == "[x order]"
        or k == "x call" or k == "[x call]" or k == "x discard" or k == "[x discard]"
        or k == "x play" or k == "[x play]" or k == "x reveal" or k == "[x reveal]" {
        try_commit(m, m.pos, 2)
    }
    else if k == "z" or k == "pass" or k == "z pass" or k == "[z pass]" {
        try_commit(m, 9, if m.stage == "order" or m.stage == "name" { 3 } else { 12 })
    }
    else if k == "f" or k == "alone" or k == "f alone" or k == "[f alone]" {
        if m.stage == "order" or m.stage == "name" { try_commit(m, 6 + m.pos, 4) }
        else { { ..m, note: 4 } }
    }
    else { { ..m, note: 1 } }
}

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
    if m.stage == "over" { if m.p1 > m.p2 { "P1 + P3 win!  [Next] [Rematch] [Reset]" } else { "P2 + P4 win!  [Next] [Rematch] [Reset]" } }
    else if cpu(m) { "${who} CPU   [C cpu] runs to your turn" }
    else if m.hidden { "Pass to ${who}. X to reveal." }
    else if m.stage == "order" { "${who}   [X order] ${suit(m.up % 4)}   [Z pass]   hand value ${bid_value({ ..m, difficulty: 3 }, m.up % 4).to_str()}\n[F alone]  (12+ usually calls, 21+ alone)" }
    else if m.stage == "name" {
        option = if can_pass(m) { "z pass" } else { "Dealer must call" }
        "${who}   [<][>] suit   [X call] ${suit(candidate(m, m.pos))}   hand value ${bid_value({ ..m, difficulty: 3 }, candidate(m, m.pos)).to_str()}\n[F alone]  ${option}"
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
    else if m.stage == "over" { "\nHint: match over - Next/rematch or Reset deals a fresh match." }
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

# End-of-match grade by winning margin; a solo loss grades F. Any
# assist or undo caps the grade at B - help is never free.
grade_letter : Model -> Str
grade_letter = |m| {
    margin = if m.p1 > m.p2 { m.p1 - m.p2 } else { m.p2 - m.p1 }
    base =
        if m.humans == 1 and m.p2 > m.p1 { "F" }
        else if margin >= 8 { "S" }
        else if margin >= 5 { "A" }
        else if margin >= 3 { "B" }
        else { "C" }
    if (m.assists > 0 or m.undos > 0) and (base == "S" or base == "A") { "B" } else { base }
}

grade_line : Model -> Str
grade_line = |m|
    if m.stage != "over" { "" }
    else {
        margin = if m.p1 > m.p2 { m.p1 - m.p2 } else { m.p2 - m.p1 }
        winner = if m.p1 > m.p2 { "P1+3 won" } else { "P2+4 won" }
        deals_word = if m.deals == 1 { "deal" } else { "deals" }
        help = if m.assists > 0 or m.undos > 0 {
            " Assists ${m.assists.to_str()}/6, undos ${m.undos.to_str()}/3 (grade capped at B)."
        } else { "" }
        "\nGrade ${grade_letter(m)} - ${winner} by ${margin.to_str()} in ${m.deals.to_str()} ${deals_word}.${help} Next/rematch or Reset to play again."
    }

buttons : Model -> Str
buttons = |m| {
    setup = if m.journal == "" and m.undos == 0 and m.stage != "over" and !cpu(m) { "[U humans] [V cpu] " } else { "" }
    if m.stage == "over" { "Buttons: [Next] [Rematch] [Reset]" }
    else if cpu(m) { "Buttons: [C cpu] [Undo] [Reset]" }
    else if m.hidden { "Buttons: ${setup}[X reveal] [Undo] [Reset]" }
    else if m.stage == "order" { "Buttons: ${setup}[X order] [Z pass] [F alone] [B auto] [Hint] [Undo] [Reset]" }
    else if m.stage == "name" {
        if can_pass(m) { "Buttons: [<] [>] [X call] [Z pass] [F alone] [B auto] [Hint] [Undo] [Reset]" }
        else { "Buttons: [<] [>] [X call] [F alone] [B auto] [Hint] [Undo] [Reset]" }
    }
    else if m.stage == "discard" { "Buttons: [<] [>] [X discard] [B auto] [Hint] [Undo] [Reset]" }
    else { "Buttons: [<] [>] [X play] [B auto] [Hint] [Undo] [Reset]" }
}

view : Model -> Str
view = |m| {
    score = "EUCHRE    P1+3 ${m.p1.to_str()}    P2+4 ${m.p2.to_str()}"
    solo = if m.sleeping != 0 { " solo" } else { "" }
    contract = if m.maker == 0 { m.stage } else { "P${m.maker.to_str()}${solo}" }
    round = "Hand ${m.deals.to_str()}  ${contract}  Tricks ${m.odd.to_str()}-${m.even.to_str()}  Assists ${m.assists.to_str()}/6  Undos ${m.undos.to_str()}/3"
    detail = "Dealer P${m.dealer.to_str()}   Up ${face(m.up)}   Trump ${suit(m.trump)}"
    level = if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }
    setup = if m.journal == "" and m.undos == 0 and m.stage != "over" and !cpu(m) { "\n[U humans] ${m.humans.to_str()}   [V cpu] ${level}" } else { "" }
    note_line = if m.note == 0 { "" } else { "\n! ${note_text(m.note)}" }
    "${score}\n${goal_line(m)}\n${round}\n${detail}\n${m.report}\n${m.last}\nTable${m.table}\n${rack(m)}\n${prompt(m)}${grade_line(m)}${hint_line(m)}${note_line}\n${buttons(m)}${setup}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), id_cohort_spec(m))

id_raw_records : Model -> Str
id_raw_records = |m| {
    score = if m.p1 > m.p2 { m.p1 } else { m.p2 }
    auto = if cpu(m) { "true" } else { "false" }
    leader = if m.p1 > m.p2 { "p1" } else if m.p2 > m.p1 { "p2" } else { "tied" }
    danger_flag = if danger(m) { "true" } else { "false" }
    grade = if m.stage == "over" { grade_letter(m) } else { "-" }
    summary = "Euchre Table ${m.outcome}, ${m.p1.to_str()} to ${m.p2.to_str()}"
    result = "{\"app_id\":\"euchre-table\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score.to_str()},\"outcome\":\"${m.outcome}\",\"summary\":\"${summary}\"}"
    "{\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"cpu\":${auto},\"stage\":\"${m.stage}\",\"deals\":${m.deals.to_str()},\"seat\":${m.seat.to_str()},\"p1\":${m.p1.to_str()},\"p2\":${m.p2.to_str()},\"p3\":${m.p1.to_str()},\"p4\":${m.p2.to_str()},\"score\":${score.to_str()},\"goal\":10,\"leader\":\"${leader}\",\"danger\":${danger_flag},\"grade\":\"${grade}\",\"assists\":${m.assists.to_str()},\"undos\":${m.undos.to_str()},\"app_result\":${result}}"
}

# First to 10 takes at most 19 deals. Each allows 8 bids + 20 plays
# or 4 bids + 1 discard + 20 plays: 13 + 19 * 28 = 545 bytes in the
# base form. When the hint is on, a note is showing, or any assist/
# undo budget has been spent, the save appends a fixed 6-byte suffix
# "|<hint><note:2 digits><undos><assists>" (at most 551 bytes), so
# restoring can never refill a spent budget. With none of those the
# save is byte-identical to the legacy form. Legacy saves carrying
# the old "|<hint><note>" suffix still restore (budgets untouched),
# and the canonical round-trip check below rejects every other
# non-canonical or out-of-range suffix.
snapshot_base : Model -> Str
snapshot_base = |m| {
    veil = if m.hidden { "1" } else { "0" }
    "EU${(m.seed + 1000000).to_str()}${m.humans.to_str()}${m.difficulty.to_str()}${m.pos.to_str()}${veil}${m.journal}"
}

snapshot : Model -> Str
snapshot = |m|
    if !m.hint and m.note == 0 and m.undos == 0 and m.assists == 0 {
        snapshot_base(m)
    } else {
        hint_flag = if m.hint { "1" } else { "0" }
        note_pad = if m.note < 10 { "0${m.note.to_str()}" } else { m.note.to_str() }
        "${snapshot_base(m)}|${hint_flag}${note_pad}${m.undos.to_str()}${m.assists.to_str()}"
    }

# The pre-budget suffix form, accepted on restore only.
legacy_snapshot : Model -> Str
legacy_snapshot = |m|
    if m.undos != 0 or m.assists != 0 { "" }
    else if !m.hint and m.note == 0 { snapshot_base(m) }
    else {
        hint_flag = if m.hint { "1" } else { "0" }
        "${snapshot_base(m)}|${hint_flag}${m.note.to_str()}"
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
    if n < 13 or n > 551 {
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
            # Suffix after the journal: new fixed-width form (5 chars)
            # or legacy "|<hint><note>" (2-3 chars). Absent in the
            # oldest saves. Range checks plus the canonical
            # round-trip check reject forged budgets and notes.
            tail = List.fold(List.drop_first(bytes, 13), { seen: Bool.False, text: "" }, |acc, byte|
                if acc.seen { { seen: Bool.True, text: "${acc.text}${RocText.text_of([byte])}" } }
                else if byte == 124 { { seen: Bool.True, text: "" } }
                else { acc })
            tail_bytes = Str.to_utf8(tail.text)
            tail_len = List.len(tail_bytes)
            hint_flag = tail.seen and number(tail_bytes, 0, 1) == 1
            note_code =
                if tail_len == 5 { number(tail_bytes, 1, 2) }
                else if tail.seen and tail_len > 1 { number(tail_bytes, 1, tail_len - 1) }
                else if tail.seen { 99 } else { 0 }
            undos_saved = if tail_len == 5 { number(tail_bytes, 3, 1) } else { 0 }
            assists_saved = if tail_len == 5 { number(tail_bytes, 4, 1) } else { 0 }
            saved = { ..replay, pos: pos, hidden: veil, hint: hint_flag, note: note_code,
                undos: undos_saved, assists: assists_saved }
            if (veil and !replay.hidden) or ((veil or cpu(replay)) and pos != 0)
                or pos >= choices(replay) or note_code > 17
                or undos_saved > 3 or assists_saved > 6
                or (tail.seen and tail_len != 2 and tail_len != 3 and tail_len != 5)
                or (tail.seen and number(tail_bytes, 0, 1) > 1)
                or (tail_len != 5 and note_code > 14)
                or (snapshot(saved) != text and legacy_snapshot(saved) != text) { init(0) }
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
    and Str.contains(records(automatic), "\"cpu\":true") and Str.starts_with(wants(automatic), "{")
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
    end = List.fold(List.repeat("", 532), init(0), |m, _step| commit(m, bot(m)))
    end.stage == "over" and update(end, 1, "next").seed == 1
    and update(end, 1, "n").seed == 1 and update(end, 1, "rematch").difficulty == 2
    and update(end, 1, "reset").seed == 7919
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
# The game must end by the mathematical limit (internal bot commits;
# the player-facing b assist is capped and cannot auto-play a match).
# Replay rechecks every CPU decision, including forced bids, prepared
# discards and lone tricks. Extra keys on the over stage are loud and
# change nothing but the note; Reset jumps the seed instead of
# replaying the same shoe. The base snapshot keeps the 545-byte cap;
# the fixed budget suffix adds at most 6 bytes (551).
expect {
    end = List.fold(List.repeat("", 532), init(0), |m, _step| commit(m, bot(m)))
    end.stage == "over" and (end.p1 >= 10 or end.p2 >= 10) and !cpu(end)
    and { ..play(end, "bcxuwh"), note: 0 } == end and play(end, "bcxuwh").note == 10
    and update(end, 1, "reset").seed == 7919 and update(end, 1, "rematch").seed == 1
    and restore(snapshot(end)) == end and List.len(Str.to_utf8(snapshot(end))) <= 545
    and List.len(Str.to_utf8(snapshot({ ..end, note: 10, assists: 6, undos: 3 }))) <= 551
    and Str.contains(view(end), "Buttons: [Next] [Rematch] [Reset]")
}

# Oracle: goal/leader/DANGER line and declared button row.
expect {
    start = init(0)
    danger_game = { ..start, p1: 9, p2: 7, maker: 2, odd: 2, even: 0, stage: "play" }
    Str.contains(view(start), "Goal first to 10 | tied | P1+3 needs 10, P2+4 needs 10")
    and Str.contains(view(danger_game), "P1+3 leads by 2")
    and Str.contains(view(danger_game), "DANGER: P1+3 at match point")
    and Str.contains(view(danger_game), "one more euchres the call")
    and Str.contains(view(start), "Buttons: [U humans] [V cpu] [X order] [Z pass] [F alone] [B auto] [Hint] [Undo] [Reset]")
    and Str.contains(records(danger_game), "\"leader\":\"p1\"")
    and Str.contains(records(danger_game), "\"danger\":true")
    and Str.contains(records(start), "\"leader\":\"tied\"")
}

# Oracle: the hint is private to the revealed human seat on turn.
# Pressing Hint on a hidden handoff or a CPU seat is rejected loudly,
# spends no assist, and shows no suggestion; records never carry
# the hint or a hand.
expect {
    revealed = update(init(0), 1, "hint")
    hotseat = play(init(12), "uuuxz")
    hidden_hint = update(hotseat, 1, "h")
    cpu_turn = play(init(39), "x")
    cpu_hint = update(cpu_turn, 1, "Hint")
    Str.contains(view(revealed), "Hint for P1 only:") and revealed.assists == 1
    and hidden_hint.note == 17 and !hidden_hint.hint and hidden_hint.assists == 0
    and !Str.contains(view(hidden_hint), "Hint for P2 only:")
    and rack(hidden_hint) == "Hand -"
    and cpu_hint.note == 17 and !cpu_hint.hint and cpu_hint.assists == 0
    and !Str.contains(view(cpu_hint), "Hint for P")
    and !Str.contains(records(revealed), "Hint")
    and !Str.contains(records(hidden_hint), "Hint")
    and restore(snapshot(revealed)) == revealed
    and restore("EU100000042019999|00") == init(0)
    and restore("EU100000042019999|099") == init(0)
}

# Oracle: undo drops the last human decision plus CPU replies, hides
# the reopened hotseat hand, and cannot reopen a finished match. Hotseat
# keys: uuu = 4 humans, x reveal P1, z P1 passes, x reveal P2, x P2
# orders (journal "90", dealer to discard); undo drops P2's order and
# reopens P2's hand hidden, journal back to "9".
expect {
    ordered = play(init(39), "x")
    ran = play(ordered, "c")
    undone = update(ran, 1, "undo")
    hotseat = play(init(12), "uuuxzxx")
    hot_undone = update(hotseat, 1, "w")
    end = List.fold(List.repeat("", 532), init(0), |m, _step| commit(m, bot(m)))
    reopened = update(end, 1, "Undo")
    undone.journal == "" and undone.seat == 1 and undone.stage == "order" and undone.note == 9
    and undone.undos == 1
    and restore(snapshot(undone)) == undone
    and update(init(0), 1, "undo").note == 8
    and hot_undone.seat == 2 and hot_undone.journal == "9" and hot_undone.hidden and rack(hot_undone) == "Hand -"
    and reopened.stage == "over" and reopened.note == 10 and reopened.journal == end.journal
    and update(end, 1, "next").seed == 1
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
# trick, CPU replies via c), graded, and Next/Reset keep the setup
# without carrying the hint or budgets into the fresh match.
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
    and rematch.humans == 1 and rematch.difficulty == 3 and !rematch.hint
    and rematch.assists == 0 and rematch.undos == 0
    and rematch.p1 == 0 and rematch.p2 == 0
    and update(lost, 1, "next").difficulty == 3 and !update(lost, 1, "next").hint
    and reset_hot.seed == won.seed + 7919 and reset_hot.humans == 4 and reset_hot.hidden
    and reset_hot.difficulty == 3 and !reset_hot.hint
}

# Oracle: help is capped, one-shot, and never free. Hint on spends an
# assist, toggling off does not refund it, committing switches the
# hint off, b for a human seat spends an assist while stepping a CPU
# seat is free, an exhausted budget rejects loudly with no state
# change, and any assist caps the grade at B.
expect {
    start = init(0)
    hinted = update(start, 1, "hint")
    acted = update(hinted, 1, "x")
    spent = { ..start, assists: 6 }
    auto = update(start, 1, "[B auto]")
    cpu_step = update(play(init(39), "x"), 1, "b")
    graded = { ..start, stage: "over", p1: 10, p2: 0, assists: 1 }
    hinted.hint and hinted.assists == 1
    and !update(hinted, 1, "h").hint and update(hinted, 1, "h").assists == 1
    and update(update(hinted, 1, "h"), 1, "h").assists == 2
    and !acted.hint and acted.assists == 1 and acted.journal != ""
    and auto.assists == 1 and List.len(Str.to_utf8(auto.journal)) == 1
    and cpu_step.assists == 0
    and update(spent, 1, "b").note == 15 and update(spent, 1, "b").journal == ""
    and update(spent, 1, "hint").note == 15 and !update(spent, 1, "hint").hint
    and grade_letter(graded) == "B" and grade_letter({ ..graded, assists: 0 }) == "S"
    and Str.contains(records(graded), "\"grade\":\"B\"")
    and Str.contains(records(graded), "\"assists\":1")
    and Str.contains(view(start), "Assists 0/6  Undos 0/3")
}

# Oracle: undo is capped, never refunds an assist, and undoing back
# to an empty journal does not re-unlock humans/CPU-level toggles.
expect {
    ran = play(play(init(39), "x"), "c")
    undone = update(ran, 1, "undo")
    auto_undone = update(update(init(0), 1, "b"), 1, "undo")
    undone.journal == "" and undone.undos == 1
    and update(undone, 1, "u").note == 7 and update(undone, 1, "u").humans == 1
    and update(undone, 1, "v").note == 7 and update(undone, 1, "v").difficulty == 2
    and update({ ..ran, undos: 3 }, 1, "undo").note == 16
    and update({ ..ran, undos: 3 }, 1, "undo").journal == ran.journal
    and auto_undone.journal == "" and auto_undone.undos == 1 and auto_undone.assists == 1
    and restore(snapshot(auto_undone)) == auto_undone
    and snapshot(auto_undone) == "EU10000001200|00911"
}

# Oracle: budgets ride in the snapshot and cannot be forged past
# their caps; legacy suffix saves still restore, legacy notes past
# the old range and non-canonical all-zero suffixes are rejected.
expect {
    passed = play(init(0), "uuuxzxzxzxz")
    restore("EU100000042019999|10") == { ..passed, hint: Bool.True }
    and restore("EU100000042019999|09") == { ..passed, note: 9 }
    and restore("EU100000042019999|015") == init(0)
    and restore("EU100000042019999|00000") == init(0)
    and restore("EU10000001200|00991") == init(0)
    and restore("EU10000001200|00917") == init(0)
    and restore("EU10000001200|00911").assists == 1
}

# Oracle: case canonicalisation and exact arity. Mixed-case and
# bracketed labels act; stray spaces or extra words are unknown,
# loud, and change nothing but the note. Every row's labels act.
expect {
    start = init(0)
    playing = play(start, "xc")
    naming = update(play(init(0), "uuuxzxzxzxz"), 1, "x")
    discarding = play(init(37), "uuuxxx")
    update(start, 1, "[x OrDeR]") == update(start, 1, "x")
    and update(start, 1, "ReSeT").seed == 7919
    and update(start, 1, "[hint]").hint
    and update(start, 1, " x").note == 1 and { ..update(start, 1, " x"), note: 0 } == start
    and update(start, 1, "x extra").note == 1 and update(start, 1, "reset now").note == 1
    and update(playing, 1, "[<]").pos == 4 and update(playing, 1, "[>]").pos == 1
    and update(playing, 1, "[b AuTo]") == update(playing, 1, "b")
    and Str.contains(view(naming), "Buttons: [<] [>] [X call] [Z pass] [F alone] [B auto] [Hint] [Undo] [Reset]")
    and update(naming, 1, "[X call]") == update(naming, 1, "x")
    and Str.contains(view(discarding), "[X discard] [B auto] [Hint] [Undo] [Reset]")
    and update(discarding, 1, "[X discard]") == update(discarding, 1, "x")
}

# Oracle: Next escalates the CPU level after a P1+3 win (capped at
# Hard, not after a loss or in all-human play); Rematch keeps the
# level on the next seed; Reset jumps the seed. Seeds deal
# different shoes, so no restart replays a memorised deal.
expect {
    won = { ..init(7), stage: "over", p1: 10, p2: 3, humans: 1, difficulty: 1 }
    lost = { ..won, p1: 3, p2: 10 }
    update(won, 1, "next").difficulty == 2 and update(won, 1, "next").seed == 8
    and update({ ..won, difficulty: 3 }, 1, "next").difficulty == 3
    and update(lost, 1, "next").difficulty == 1
    and update({ ..won, humans: 4 }, 1, "next").difficulty == 1
    and update(won, 1, "rematch").difficulty == 1 and update(won, 1, "rematch").seed == 8
    and update(won, 1, "reset").seed == 7926 and update(won, 1, "reset").difficulty == 1
    and init(0).pile != init(1).pile and init(0).up != init(1).up
    and init(0).pile != init(7919).pile
}

# Dynamic Cohort: selecting difficulty updates emitted board_variant and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}
