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

# Word/button aliases canonicalise to the tape keys before any tape or
# logbook entry is made. Capitals are accepted everywhere: the view
# prompts A/D/Z/H/X/N, the button row sends Left/Right/Hold/Hint/Deal/
# Draw/Next/Reset, and a text box or terminal may send any casing.
normalize : Str -> Str
normalize = |ev|
    if ev == "left" or ev == "Left" or ev == "LEFT" or ev == "A" { "a" }
    else if ev == "right" or ev == "Right" or ev == "RIGHT" or ev == "D" { "d" }
    else if ev == "hold" or ev == "Hold" or ev == "HOLD" or ev == "Z" { "z" }
    else if ev == "deal" or ev == "Deal" or ev == "DEAL"
        or ev == "draw" or ev == "Draw" or ev == "DRAW"
        or ev == "play" or ev == "Play" or ev == "PLAY"
        or ev == "enter" or ev == "Enter" or ev == "ENTER" or ev == "X" { "x" }
    else if ev == "hint" or ev == "Hint" or ev == "HINT" or ev == "H" { "h" }
    else if ev == "next" or ev == "Next" or ev == "NEXT" or ev == "N" { "n" }
    else if ev == "reset" or ev == "Reset" or ev == "RESET"
        or ev == "restart" or ev == "Restart" or ev == "RESTART" { "reset" }
    else { ev }

# Suggested holds: a made hand stays pat; a four-flush or a four-card
# straight draw is kept whole instead of being broken for high cards;
# otherwise keep pairs/trips and every jack-or-better card (aces too).
hint_pick : Model -> U64
hint_pick = |m|
    if rank(m.cards) >= 5 { 31 }
    else if flush_draw_mask(m) != 0 { flush_draw_mask(m) }
    else if straight_draw_mask(m) != 0 { straight_draw_mask(m) }
    else {
        List.fold(List.map_with_index(m.cards, |card, i| (card, i)), 0, |mask, pair| {
            r = pair.0 % 13
            copies = List.len(List.keep_if(m.cards, |c| c % 13 == r))
            if copies >= 2 or r == 0 or r >= 10 { mask + (List.get(weights, pair.1) ?? 0) } else { mask }
        })
    }

# Hold mask of the four cards sharing a suit, or 0 when there is none.
flush_draw_mask : Model -> U64
flush_draw_mask = |m|
    List.fold([0, 1, 2, 3], 0, |best, suit| {
        count = List.len(List.keep_if(m.cards, |c| c / 13 == suit))
        mask = List.fold(List.map_with_index(m.cards, |card, i| (card, i)), 0, |acc, pair|
            if pair.0 / 13 == suit { acc + (List.get(weights, pair.1) ?? 0) } else { acc })
        if count == 4 { mask } else { best }
    })

# Hold mask of four distinct ranks inside one five-rank window (the
# wheel A-2-3-4-5 and the broadway T-J-Q-K-A windows included), or 0.
straight_draw_mask : Model -> U64
straight_draw_mask = |m| {
    windows = [
        [0, 1, 2, 3, 4], [1, 2, 3, 4, 5], [2, 3, 4, 5, 6], [3, 4, 5, 6, 7],
        [4, 5, 6, 7, 8], [5, 6, 7, 8, 9], [6, 7, 8, 9, 10], [7, 8, 9, 10, 11],
        [8, 9, 10, 11, 12], [9, 10, 11, 12, 0],
    ]
    List.fold(windows, 0, |best, window| {
        present = List.len(List.keep_if(window, |r| List.any(m.cards, |c| c % 13 == r)))
        inside = List.len(List.keep_if(m.cards, |c| List.contains(window, c % 13)))
        mask = List.fold(List.map_with_index(m.cards, |card, i| (card, i)), 0, |acc, pair|
            if List.contains(window, pair.0 % 13) { acc + (List.get(weights, pair.1) ?? 0) } else { acc })
        if present == 4 and inside == 4 { mask } else { best }
    })
}

update : Model, U64, Str -> Model
update = |m, _pid, ev| step(m, normalize(ev))

# Next is always live: after the fifth hand it starts the next run,
# and mid-run it abandons this run for the next seed.
step : Model, Str -> Model
step = |m, ev|
    if ev == "reset" { init(m.seed) }
    else if ev == "n" { init(m.seed + 1) }
    else if outcome(m) != "in_progress" { m }
    else if ev == "h" and m.active { select_at(m, m.choice, hint_pick(m)) }
    else if ev == "x" { if m.active { draw(m) } else { deal(m) } }
    else if ev == "a" { select_at(m, (m.choice + 4) % 5, m.pick) }
    else if ev == "d" { select_at(m, (m.choice + 1) % 5, m.pick) }
    else if ev == "z" {
        bit = (List.get(weights, m.choice) ?? 0)
        mask = if held(m.pick, bit) { m.pick - bit } else { m.pick + bit }
        select_at(m, m.choice, mask)
    } else { m }

# Signed chip change against the five-chip start, for score feedback.
net_text : U64 -> Str
net_text = |chips|
    if chips >= 5 { "+${(chips - 5).to_str()}" } else { "-${(5 - chips).to_str()}" }

held_count : U64 -> U64
held_count = |mask| List.len(List.keep_if(weights, |bit| held(mask, bit)))

# Smallest paying hand whose return reaches a needed chip return.
need_label : U64 -> Str
need_label = |need|
    if need <= 1 { "Jacks or better" }
    else if need == 2 { "Two pair" }
    else if need == 3 { "Three of a kind" }
    else if need == 4 { "Straight" }
    else if need <= 6 { "Flush" }
    else if need <= 9 { "Full house" }
    else if need <= 25 { "Four of a kind" }
    else if need <= 50 { "Straight flush" }
    else { "Royal flush" }

# Escalation feedback derived from chips and hands left: the return
# still needed to finish above five, a DANGER call on the final hand
# or a short stack, and a clinch once losing out still finishes ahead.
pressure : Model -> Str
pressure = |m|
    if outcome(m) != "in_progress" { "" }
    else {
        remaining = 5 - m.rounds
        if m.chips > 5 + remaining {
            "WIN CLINCHED: even losing every hand left finishes above 5"
        } else {
            need = 6 + remaining - m.chips
            if remaining == 1 {
                "DANGER final hand: need ${need_label(need)} (${need.to_str()} back) to win, ${(need - 1).to_str()} back only draws"
            } else if m.chips <= 2 {
                "DANGER short stack: need ${need.to_str()} back over ${remaining.to_str()} hands to finish above 5"
            } else {
                "Need ${need.to_str()} back over ${remaining.to_str()} hands to finish above 5"
            }
        }
    }

view : Model -> Str
view = |m| {
    result = outcome(m)
    hands_left = if m.rounds >= 5 { 0 } else { 5 - m.rounds }
    head = "GILDED DRAW  hand ${m.rounds.to_str()}/5 settled  Score ${m.chips.to_str()} chips (net ${net_text(m.chips)})  ${hands_left.to_str()} to play"
    empty = List.is_empty(m.cards)
    cards = if empty { "?? ?? ?? ?? ??" } else { faces(m.cards) }
    mask = if m.active { m.pick } else { m.kept }
    locks = Str.join_with(List.map(weights, |bit| if held(mask, bit) { "H " } else { "- " }), " ")
    cursor = Str.join_with(List.map_with_index(weights, |_v, i| if m.active and i == m.choice { "^ " } else { ". " }), " ")
    r = if empty { 0 } else { rank(m.cards) }
    status =
        if empty { "Goal: finish 5 hands above 5 chips. Jacks or better pays." }
        else if m.active {
            pat = if award(r) > 0 { "  pays ${award(r).to_str()} if held pat" } else { "" }
            "Hand  ${label(r)}  held ${held_count(m.pick).to_str()}/5${pat}"
        } else {
            net = if award(r) >= 1 { "+${(award(r) - 1).to_str()}" } else { "-1" }
            "${label(r)}  returns ${award(r).to_str()} (net ${net})  score ${m.chips.to_str()} chips"
        }
    breaking = m.active and r >= 5 and m.pick != 31
    alert =
        if breaking { "DANGER: this draw breaks a made ${label(r)} - hold all five (Hint) to keep it\n" }
        else if pressure(m) != "" { "${pressure(m)}\n" }
        else { "" }
    prompt =
        if result == "won" { "YOU WIN with ${m.chips.to_str()} chips (net ${net_text(m.chips)})  N/Next new run   reset replay" }
        else if result == "draw" { "DRAW at ${m.chips.to_str()} chips  N/Next new run   reset replay" }
        else if result == "lost" { "YOU LOSE with ${m.chips.to_str()} chips (net ${net_text(m.chips)})  N/Next new run   reset replay" }
        else if m.active { "A/D or Left/Right move ^   Z/Hold toggle H   H/Hint   X/Draw settle" }
        else { "X/Deal deal for 1 chip   Goal finish 5 hands above 5" }
    "${head}\n${cards}\n${locks}\n${cursor}\n${status}\n${alert}${prompt}\n[Left] [Right] [Hold] [Hint] [Deal] [Draw] [Next] [Reset]\nJJ+ 1  Two pair 2  Trips 3\nRun 4  Flush 6  House 9  Four 25\nStraight flush 50  Royal 250"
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

# Lane VY expects. Names: lose_to_completion, capitals_tape_wins,
# word_and_button_casings, hint_keeps_draws, danger_and_clinch_view,
# next_abandons_mid_run.
# lose_to_completion: discarding all five every hand on seed zero
# settles all five hands and loses; next/reset/snapshot still work.
expect {
    lose = play(init(0), "xxxxxxxxxx")
    lose.rounds == 5 and lose.chips == 3 and outcome(lose) == "lost"
        and update(lose, 1, "Next") == init(1)
        and update(lose, 1, "Reset") == init(0)
        and restore(snapshot(lose)) == lose
        and Str.contains(view(lose), "YOU LOSE")
}
# capitals_tape_wins: the documented winning route typed in capitals
# canonicalises to the same tape keys and wins identically.
expect play(init(0), "XDZAAZXXXXXXXXZDZDZX") == finish
    and Str.contains(view(finish), "YOU WIN")
# word_and_button_casings: every declared button/word, in the casing
# the view shows and in shouting case, reaches the same key.
expect normalize("Left") == "a" and normalize("RIGHT") == "d"
    and normalize("Hold") == "z" and normalize("HINT") == "h"
    and normalize("Deal") == "x" and normalize("DRAW") == "x"
    and normalize("Next") == "n" and normalize("Reset") == "reset"
    and update(update(update(init(0), 1, "Deal"), 1, "Right"), 1, "Hold") == play(init(0), "xdz")
    and Str.contains(view(init(0)), "[Deal] [Draw] [Next] [Reset]")
# hint_keeps_draws: a four-flush (with a low pair) and a four-card
# straight draw are held whole, not broken for high cards.
expect hint_pick({ ..init(0), cards: [1, 2, 4, 6, 14] }) == 15
    and hint_pick({ ..init(0), cards: [4, 18, 32, 46, 12] }) == 15
# danger_and_clinch_view: final-hand need, clinch, and breaking a
# made hand are all called out in the view.
expect Str.contains(view({ ..init(0), rounds: 4, chips: 5 }), "DANGER final hand: need Two pair")
    and Str.contains(view({ ..init(0), rounds: 4, chips: 9 }), "WIN CLINCHED")
    and Str.contains(view({ ..play(init(0), "x"), cards: [1, 15, 29, 43, 5] }), "DANGER: this draw breaks a made Straight")
# next_abandons_mid_run: Next is live before the fifth hand too.
expect update(play(init(0), "x"), 1, "Next") == init(1)
