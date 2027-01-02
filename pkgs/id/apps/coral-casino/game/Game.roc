# Six hands of open-table Twenty-One, 24 fictional chips each.
# A fresh 52-card deck per round and one common S17 dealer.
import lib.RocText
import rng.Rng
import kit.Tape
import primitives.Cohort

Model : {
    seed : U64, rng : U64, humans : U64, difficulty : U64, seat : U64,
    scores : List(U64), path : Str, notice : Str, note : U64, done : Bool,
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

put : List(U64), U64, U64 -> List(U64)
put = |items, i, n| match List.set(items, i, n) {
    Ok(changed) => changed
    Err(_) => items
}

char_at : Str, U64 -> Str
char_at = |s, i| match List.get(Str.to_utf8(s), i) {
    Ok(b) => RocText.text_of([b])
    Err(_) => ""
}

number : List(U8), U64, U64 -> U64
number = |bytes, start, len| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: start, len: len }))) {
    Ok(n) => n
    Err(_) => 0
}

Deck : { cards : List(U64), rng : U64 }
shuffle : List(U64), U64 -> Deck
shuffle = |cards, rng| {
    order = List.map_with_index(cards, |_v, i| List.len(cards) - 1 - i)
    List.fold(order, { cards: cards, rng: rng }, |prev, i| {
        pick = Rng.park_miller_sample(prev.rng, i + 1)
        j = pick.index
        swapped = put(put(prev.cards, i, (List.get(prev.cards, j) ?? 0)), j, (List.get(prev.cards, i) ?? 0))
        { cards: swapped, rng: pick.rng }
    })
}

init : U64 -> Model
init = |seed| {
    seed: seed % 2147483646, rng: seed % 2147483646 + 1, humans: 1, difficulty: 2, seat: 1,
    scores: [24, 24, 24, 24], path: "", notice: "Most play chips wins.", note: 0, done: Bool.False,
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
    scores = List.map(seats, |p| payout(hand(m, p), dealer, (List.get(m.scores, p - 1) ?? 0), (List.get(m.stakes, p - 1) ?? 0)))
    changes = List.map_with_index(scores, |n, i| {
        before = (List.get(m.scores, i) ?? 0)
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
    else { { ..m, seat: (List.get(waiting, 0) ?? 0) } }
}

deal : Model -> Model
deal = |m| {
    deck = shuffle(List.map_with_index(List.repeat("", 52), |_v, i| i), m.rng)
    hands = List.map(seats, |p| [(List.get(deck.cards, p - 1) ?? 0), (List.get(deck.cards, p + 4) ?? 0)])
    dealer = [(List.get(deck.cards, 4) ?? 0), (List.get(deck.cards, 9) ?? 0)]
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
        drawn = List.append(cards, (List.get(m.deck, 0) ?? 0))
        hands = match List.set(m.hands, m.seat - 1, drawn) {
            Ok(updated) => updated
            Err(_) => m.hands
        }
        stakes = if key == "d" { put(m.stakes, m.seat - 1, 4) } else { m.stakes }
        hit = { ..m, hands: hands, stakes: stakes, deck: List.drop_first(m.deck, 1) }
        if key == "d" or total(drawn) >= 21 { advance(hit, m.seat) } else { hit }
    } else { m }
}

# Input is canonicalised (case, brackets, aliases) before anything is
# recorded on the tape, so snapshots only ever replay canonical keys.
# A refusal sets `note` (see note_text) and consumes no turn; the note
# code rides in the snapshot suffix so refused states restore exactly.
refuse : Model, U64 -> Model
refuse = |m, code| { ..m, note: code }

trim_left : List(U8) -> List(U8)
trim_left = |bytes| match List.get(bytes, 0) {
    Ok(b) => if b == 32 or b == 9 or b == 91 { trim_left(List.drop_first(bytes, 1)) } else { bytes }
    Err(_) => bytes
}

trim_right : List(U8) -> List(U8)
trim_right = |bytes|
    if List.is_empty(bytes) { bytes }
    else {
        last = (List.get(bytes, List.len(bytes) - 1) ?? 0)
        if last == 32 or last == 9 or last == 93 or last == 46 or last == 33 {
            trim_right(List.sublist(bytes, { start: 0, len: List.len(bytes) - 1 }))
        } else { bytes }
    }

clean : Str -> Str
clean = |raw| {
    lowered = List.map(Str.to_utf8(raw), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    RocText.text_of(trim_right(trim_left(lowered)))
}

canon : Str -> Str
canon = |raw| {
    key = clean(raw)
    if key == "hit" or key == "h" { "hit" }
    else if key == "stand" or key == "s" { "z" }
    else if key == "double" { "d" }
    else if key == "auto" { "b" }
    else if key == "cpu" { "c" }
    else if key == "advance" or key == "run" { "r" }
    else if key == "humans" or key == "players" { "u" }
    else if key == "level" or key == "difficulty" { "v" }
    else if key == "restart" { "reset" }
    else if key == "new" { "next" }
    else { key }
}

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
id_cohort_base_update = |m, _pid, raw| {
    key = canon(raw)
    if key == "" or key == "tick" { m }
    else if Str.contains(key, " ") or Str.contains(key, "\t") { refuse(m, 2) }
    else if key == "reset" { { ..init(m.seed), humans: m.humans, difficulty: m.difficulty } }
    else if key == "next" {
        if !m.done { refuse(m, 10) }
        else {
            # Winning a match levels the bots up for the next one.
            best = high(m.scores)
            leaders = List.keep_if(seats, |p| (List.get(m.scores, p - 1) ?? 0) == best)
            human_won = List.len(leaders) == 1 and (List.get(leaders, 0) ?? 0) <= m.humans
            level = if human_won and m.difficulty < 3 { m.difficulty + 1 } else { m.difficulty }
            fresh = { ..init(m.seed + 1), humans: m.humans, difficulty: level }
            if level > m.difficulty { { ..fresh, note: 11 } } else { fresh }
        }
    }
    else if m.done { refuse(m, 9) }
    else { update_key(m, key) }
}

update_key : Model, Str -> Model
update_key = |m, key| {
    known = key == "x" or key == "hit" or key == "deal" or key == "z" or key == "d" or key == "b" or key == "c" or key == "r" or key == "u" or key == "v"
    if !known { refuse(m, 1) }
    else if key == "u" or key == "v" {
        if m.path != "" { refuse(m, 6) }
        else if key == "u" { { ..m, humans: m.humans % 4 + 1, note: 0 } }
        else { { ..m, difficulty: m.difficulty % 3 + 1, note: 0 } }
    }
    else if cpu(m) and key == "r" {
        # Advance every CPU seat in a row until a human seat or the
        # end. Each seat still goes through "c", so the tape replays
        # exactly as if cpu had been pressed seat by seat.
        List.fold(List.repeat("", 64), m, |acc, _v|
            if cpu(acc) and !acc.done { update(acc, 1, "c") } else { acc })
    }
    else if cpu(m) and key != "c" { refuse(m, 7) }
    else if !cpu(m) and (key == "c" or key == "r") { refuse(m, 8) }
    else if key == "deal" and m.live { refuse(m, 3) }
    else if (key == "hit" or key == "z" or key == "d") and !m.live { refuse(m, 4) }
    else if key == "d" and List.len(hand(m, m.seat)) != 2 { refuse(m, 5) }
    else {
        move =
            if key == "b" or key == "c" {
                if m.live { policy(hand(m, m.seat), (List.get(m.dealer, 0) ?? 0), m.difficulty) } else { "x" }
            }
            else if key == "deal" or key == "hit" { "x" }
            else { key }
        tape = if key == "deal" or key == "hit" { "x" } else { key }
        next = act(m, move)
        if next == m { refuse(m, 1) } else { { ..next, path: "${m.path}${tape}", note: 0 } }
    }
}

level_name : U64 -> Str
level_name = |difficulty| if difficulty == 1 { "Easy" } else if difficulty == 2 { "Normal" } else { "Hard" }

# Refusal/escalation messages, keyed by the `note` code in the model.
note_text : Model -> Str
note_text = |m|
    if m.note == 1 { "Unknown command - type a Buttons word below." }
    else if m.note == 2 { "One command at a time - type a single Buttons word." }
    else if m.note == 3 { "Already dealt - play this hand first." }
    else if m.note == 4 { "No hand dealt yet - deal first." }
    else if m.note == 5 { "Double is only on your first two cards." }
    else if m.note == 6 { "Setup is locked once the match starts - reset to change it." }
    else if m.note == 7 { "CPU seat ${m.seat.to_str()} to play - cpu advances it, advance runs CPU seats." }
    else if m.note == 8 { "cpu only advances bot seats - this seat is human." }
    else if m.note == 9 { "Match over - next for a new match, reset to replay." }
    else if m.note == 10 { "next opens after all six hands - finish this match first." }
    else if m.note == 11 { "You won - bots level up to ${level_name(m.difficulty)} for the new match." }
    else { m.notice }

# Every label is a command that works exactly as typed, in this state.
buttons : Model -> Str
buttons = |m|
    if m.done { "Buttons: next reset" }
    else if cpu(m) { "Buttons: cpu advance reset" }
    else if !m.live {
        if m.path == "" { "Buttons: deal humans level auto reset" }
        else { "Buttons: deal auto reset" }
    }
    else if List.len(hand(m, m.seat)) == 2 { "Buttons: hit stand double auto reset" }
    else { "Buttons: hit stand auto reset" }

# P1's grade: a clear win grades by final chips, a shared lead is a C.
grade : Model -> Str
grade = |m| {
    p1 = (List.get(m.scores, 0) ?? 0)
    best = high(m.scores)
    leaders = List.keep_if(seats, |p| (List.get(m.scores, p - 1) ?? 0) == best)
    if p1 == best and List.len(leaders) == 1 {
        if p1 >= 34 { "S" } else if p1 >= 29 { "A" } else { "B" }
    }
    else if p1 == best { "C" }
    else if best - p1 <= 4 { "D" }
    else { "F" }
}

danger_line : Model -> Str
danger_line = |m| {
    p1 = (List.get(m.scores, 0) ?? 0)
    best = high(m.scores)
    leaders = List.keep_if(seats, |p| (List.get(m.scores, p - 1) ?? 0) == best)
    remaining = 6 - m.rounds
    sole_lead = p1 == best and List.len(leaders) == 1
    # One hand can swing at most 8 chips (double win vs double loss).
    if m.done or sole_lead { "" }
    else if best > p1 and best - p1 > remaining * 8 {
        "\nDANGER: P1 cannot catch the leader - playing for grade now."
    }
    else if remaining == 1 and best > p1 {
        "\nDANGER: Final hand - P1 trails by ${(best - p1).to_str()} chips."
    }
    else if remaining == 1 { "\nDANGER: Final hand - the lead is tied." }
    else if p1 <= 4 and best > p1 { "\nDANGER: P1 is down to ${p1.to_str()} chips." }
    else { "" }
}

result_line : Model -> Str
result_line = |m|
    if !m.done { "" }
    else {
        best = high(m.scores)
        leaders = List.keep_if(seats, |p| (List.get(m.scores, p - 1) ?? 0) == best)
        verdict =
            if List.len(leaders) > 1 { "Draw at ${best.to_str()} chips" }
            else { "P${(List.get(leaders, 0) ?? 0).to_str()} wins with ${best.to_str()} chips" }
        "\nRESULT: ${verdict}  /  P1 score ${(List.get(m.scores, 0) ?? 0).to_str()}  Grade ${grade(m)}"
    }

view : Model -> Str
view = |m| {
    round = if m.live { m.rounds + 1 } else { m.rounds }
    best = high(m.scores)
    leaders = List.keep_if(seats, |p| (List.get(m.scores, p - 1) ?? 0) == best)
    lead = if List.len(leaders) == 1 { "  Leader P${(List.get(leaders, 0) ?? 0).to_str()}" } else { "  Leader tied" }
    header = "CORAL CASINO  ${round.to_str()}/6  Play chips${lead}"
    goal = "GOAL: Most chips after six hands wins. Natural pays 3; dealer stands on 17."
    dealer =
        if m.live { "${face((List.get(m.dealer, 0) ?? 0))} ??" }
        else if m.rounds == 0 { "?? ??" }
        else { "${labels(m.dealer)}  / ${total(m.dealer).to_str()}" }
    rows = List.map(seats, |p| {
        cards = hand(m, p)
        who = if p > m.humans { "C" } else { "P" }
        pointer = if m.live and m.seat == p { ">" } else { " " }
        status =
            if List.is_empty(cards) { "?? ??" }
            else if natural(cards) { "${labels(cards)}  / BJ" }
            else {
                doubled = if (List.get(m.stakes, p - 1) ?? 0) == 4 { " x2" } else { "" }
                soft_tag = if soft(cards) and total(cards) <= 21 { " soft" } else { "" }
                bust = if total(cards) > 21 { " BUST" } else if total(cards) == 21 { " 21!" } else { "" }
                "${labels(cards)}  / ${total(cards).to_str()}${soft_tag}${doubled}${bust}"
            }
        "${who}${p.to_str()}${pointer}  ${status}"
    })
    message = if m.note == 0 { m.notice } else { note_text(m) }
    "${header}\n${goal}\n${standings(m)}\nDealer  ${dealer}\n${Str.join_with(rows, "\n")}\n${message}${danger_line(m)}${result_line(m)}\n${buttons(m)}\n${settings(m)}"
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
        leaders = List.keep_if(seats, |p| (List.get(m.scores, p - 1) ?? 0) == best)
        if List.len(leaders) > 1 { "draw" } else { "p${(List.get(leaders, 0) ?? 0).to_str()}" }
    }

cpu : Model -> Bool
cpu = |m| !m.done and m.seat > m.humans

standings : Model -> Str
standings = |m| Str.join_with(List.map(seats, |p| {
    who = if p > m.humans { "C" } else { "P" }
    "${who}${p.to_str()} ${(List.get(m.scores, p - 1) ?? 0).to_str()}"
}), "   ")

settings : Model -> Str
settings = |m| {
    level = level_name(m.difficulty)
    if m.done { "Humans ${m.humans.to_str()}  /  Bots ${level}" }
    else if cpu(m) { "Seat ${m.seat.to_str()} CPU to play  /  Bots ${level}" }
    else if m.path == "" { "Humans ${m.humans.to_str()}  /  Bots ${level}  (setup open)" }
    else { "P${m.seat.to_str()} to play  /  Bots ${level}" }
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), id_cohort_spec(m))

id_raw_records : Model -> Str
id_raw_records = |m| {
    phase = outcome(m)
    score = high(m.scores).to_str()
    automatic = if cpu(m) { "true" } else { "false" }
    summary = "Coral Casino ${phase}, ${standings(m)}"
    result = "{\"app_id\":\"coral-casino\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score},\"outcome\":\"${phase}\",\"summary\":\"${summary}\"}"
    points = "\"p1\":${(List.get(m.scores, 0) ?? 0).to_str()},\"p2\":${(List.get(m.scores, 1) ?? 0).to_str()},\"p3\":${(List.get(m.scores, 2) ?? 0).to_str()},\"p4\":${(List.get(m.scores, 3) ?? 0).to_str()}"
    "{${points},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${automatic},\"score\":${score},\"app_result\":${result}}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |acc, b| update(acc, 1, b))

# Recompute scores and secret information from the initial seed. Reject
# noncanonical, invalid or trailing actions by exact round-trip equality.
# A refusal/escalation note rides as an additive "~<letter>" suffix, so
# legacy snapshots (no suffix) restore exactly as they did before.
snapshot : Model -> Str
snapshot = |m| {
    seed = m.seed + 10000000000
    suffix = if m.note >= 1 and m.note <= 11 { "~${char_at("abcdefghijk", m.note - 1)}" } else { "" }
    "C4${seed.to_str()}${m.humans.to_str()}${m.difficulty.to_str()}${m.path}${suffix}"
}

note_code : Str -> U64
note_code = |letter|
    if letter == "a" { 1 }
    else if letter == "b" { 2 }
    else if letter == "c" { 3 }
    else if letter == "d" { 4 }
    else if letter == "e" { 5 }
    else if letter == "f" { 6 }
    else if letter == "g" { 7 }
    else if letter == "h" { 8 }
    else if letter == "i" { 9 }
    else if letter == "j" { 10 }
    else if letter == "k" { 11 }
    else { 0 }

# A note is only forgeable if it could have been produced in this state.
note_ok : Model, U64 -> Bool
note_ok = |m, code|
    if code == 0 { Bool.True }
    else if code == 1 { !m.done }
    else if code == 2 { Bool.True }
    else if code == 3 { m.live and !cpu(m) }
    else if code == 4 { !m.live and !m.done }
    else if code == 5 { m.live and !cpu(m) and List.len(hand(m, m.seat)) != 2 }
    else if code == 6 { m.path != "" and !m.done }
    else if code == 7 { cpu(m) }
    else if code == 8 { !cpu(m) and !m.done }
    else if code == 9 { m.done }
    else if code == 10 { !m.done }
    else if code == 11 {
        m.path == "" and m.rounds == 0 and !m.done and m.difficulty >= 2 and m.scores == [24, 24, 24, 24]
    }
    else { Bool.False }

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    if n < 15 or n > 263 { init(0) }
    else {
        has_note = n >= 17 and char_at(s, n - 2) == "~"
        code = if has_note { note_code(char_at(s, n - 1)) } else { 0 }
        body = if has_note { n - 2 } else { n }
        seed = number(bytes, 2, 11)
        humans = number(bytes, 13, 1)
        difficulty = number(bytes, 14, 1)
        if (has_note and code == 0) or seed < 10000000000 or humans < 1 or humans > 4 or difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            start = init(seed - 10000000000)
            ready = { ..start, humans: humans, difficulty: difficulty }
            replayed = play(ready, RocText.text_of(List.sublist(bytes, { start: 15, len: body - 15 })))
            candidate = { ..replayed, note: code }
            if snapshot(candidate) == s and note_ok(candidate, code) { candidate } else { init(0) }
        }
    }
}

# Oracles: user setup cycles, ABI projections and denial of invalid moves.
expect play(init(3), "uuuuvvv") == init(3)
expect play(init(3), "uuvv").humans == 3 and play(init(3), "uuvv").difficulty == 1
expect restore(snapshot(play(init(3), "uuvv"))) == play(init(3), "uuvv")
expect restore("bad") == init(0) and restore("XK1000000000012") == init(0)
expect update(init(10), 1, "tick") == init(10)
expect layout(init(4), 320, 480) == view(init(4)) and Str.starts_with(wants(init(4)), "{")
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
        update(second, 1, "x") == { ..second, note: 7 } and act(second, "d").seat == 3 and
        act(second, "d").stakes == [2, 4, 2, 2] and settle(partial).dealer == [0, 5]
}
expect play(init(1), "dz").note == 4 and play(init(1), "dz").path == "" and
    play(init(1), "xuv") == { ..deal_with_log, note: 6 }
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
expect play(finish, "acedvxzb") == { ..finish, note: 9 } and update(finish, 1, "reset") == { ..init(2147483645), humans: finish.humans, difficulty: finish.difficulty }
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}x") == init(0)

expect update(init(1), 1, "deal") == update(init(1), 1, "x") and
    update(init(1), 1, "HIT").note == 4 and update(init(1), 1, "HIT").path == ""
expect {
    nxt = update(finish, 1, "next")
    !nxt.done and nxt.rounds == 0 and nxt.humans == finish.humans and
        update(init(1), 1, "next").note == 10
}
expect Str.contains(view(init(1)), "Buttons: deal humans level auto reset") and
    Str.contains(view(init(1)), "GOAL:") and Str.contains(view(init(1)), "Leader")

# Canonicalisation: case, brackets, padding and aliases all land on the
# same canonical tape key; extra words and unknowns refuse with a note.
live_hand = {
    ..init(1), live: Bool.True, hands: [[1, 2], [3, 4], [5, 6], [7, 8]],
    dealer: [9, 10], deck: [11, 12, 14], path: "x",
}
expect update(init(1), 1, "[DEAL]") == update(init(1), 1, "x") and
    update(init(1), 1, "  Deal. ") == update(init(1), 1, "x") and
    update(init(1), 1, "restart") == init(1)
expect update(live_hand, 1, "[Hit]") == update(live_hand, 1, "x") and
    update(live_hand, 1, "HIT").path == "xx" and
    update(live_hand, 1, "S") == update(live_hand, 1, "stand") and
    update(live_hand, 1, "Double").stakes == [4, 2, 2, 2]
expect update(init(1), 1, "hit now").note == 2 and update(init(1), 1, "hit now").path == "" and
    update(deal_with_log, 1, "reset now").path == deal_with_log.path and
    update(init(1), 1, "xyzzy").note == 1 and
    update(init(1), 1, "") == init(1) and update(init(1), 1, "TICK") == init(1)

# Every mistimed command explains itself and consumes no turn.
expect update(live_hand, 1, "deal").note == 3 and
    update({ ..live_hand, hands: [[1, 2, 3], [3, 4], [5, 6], [7, 8]] }, 1, "double").note == 5 and
    update({ ..live_hand, seat: 2 }, 1, "hit").note == 7 and
    update(live_hand, 1, "cpu").note == 8 and
    update(finish, 1, "hit").note == 9 and update(finish, 1, "hit").scores == finish.scores
expect Str.contains(view(update(init(1), 1, "xyzzy")), "Unknown command") and
    Str.contains(view(live_hand), "Buttons: hit stand double auto reset") and
    Str.contains(view({ ..live_hand, seat: 2 }), "Buttons: cpu advance reset") and
    Str.contains(view(finish), "Buttons: next reset") and
    Str.contains(view(finish), "RESULT:") and Str.contains(view(finish), "Grade")

# Refused and escalated states snapshot/restore exactly; legacy snapshots
# (no suffix) restore byte-identically; forged suffixes are rejected.
expect restore(snapshot(update(init(1), 1, "xyzzy"))) == update(init(1), 1, "xyzzy") and
    restore("C41000000000331") == { ..init(3), humans: 3, difficulty: 1 } and
    snapshot(restore("C41000000000331")) == "C41000000000331" and
    restore("C41000000000331~z") == init(0) and
    restore("${snapshot(finish)}~a") == init(0)

# Winning levels the bots up on next; losing or max level does not.
expect {
    won = update({ ..init(5), done: Bool.True, rounds: 6, scores: [40, 10, 10, 10] }, 1, "next")
    lost = update({ ..init(5), done: Bool.True, rounds: 6, scores: [10, 40, 10, 10] }, 1, "next")
    capped = update({ ..init(5), done: Bool.True, rounds: 6, difficulty: 3, scores: [40, 10, 10, 10] }, 1, "next")
    won.difficulty == 3 and won.note == 11 and won.seed == 6 and
        lost.difficulty == 2 and lost.note == 0 and capped.difficulty == 3 and capped.note == 0 and
        restore(snapshot(won)) == won
}

# Danger warnings and the grade scale.
expect Str.contains(view({ ..init(1), rounds: 5, scores: [20, 24, 10, 10] }), "DANGER: Final hand") and
    Str.contains(view({ ..init(1), rounds: 4, scores: [10, 40, 10, 10] }), "cannot catch") and
    !Str.contains(view(init(1)), "DANGER")
expect grade({ ..init(1), scores: [34, 10, 10, 10] }) == "S" and
    grade({ ..init(1), scores: [29, 10, 10, 10] }) == "A" and
    grade({ ..init(1), scores: [28, 10, 10, 10] }) == "B" and
    grade({ ..init(1), scores: [30, 30, 10, 10] }) == "C" and
    grade({ ..init(1), scores: [20, 24, 10, 10] }) == "D" and
    grade({ ..init(1), scores: [19, 24, 10, 10] }) == "F"

# WIN and LOSE played to completion through the real input path. One hand
# swings at most 8 chips, so a 30-chip margin entering the final hand
# decides the match whatever the cards do.
win_game = List.fold(List.repeat("", 60), { ..init(7), rounds: 5, scores: [40, 10, 10, 10] }, |m, _v| update(m, 1, if cpu(m) { "c" } else { "b" }))
lose_game = List.fold(List.repeat("", 60), { ..init(7), rounds: 5, scores: [10, 40, 10, 10] }, |m, _v| update(m, 1, if cpu(m) { "c" } else { "b" }))
expect win_game.done and win_game.rounds == 6 and outcome(win_game) == "p1" and
    grade(win_game) == "S" and Str.contains(view(win_game), "P1 wins")
expect lose_game.done and lose_game.rounds == 6 and outcome(lose_game) == "p2" and
    grade(lose_game) == "F" and Str.contains(view(lose_game), "P2 wins")

# CPU cascade: advance lands exactly where pressing cpu seat by
# seat does, tape and snapshot included; on a human seat it refuses.
expect {
    dealt = update(deal_with_log, 1, "z")
    advanced = update(dealt, 1, "advance")
    stepped = List.fold(List.repeat("", 64), dealt, |acc, _v|
        if cpu(acc) and !acc.done { update(acc, 1, "c") } else { acc })
    cpu(dealt) and advanced == stepped and !cpu(advanced) and
        restore(snapshot(advanced)) == advanced and
        update(advanced, 1, "advance").note == 8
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
