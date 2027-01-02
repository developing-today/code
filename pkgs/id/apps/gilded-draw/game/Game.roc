# Five hands of Jacks or Better. Choice is a card index and pick
# stores five hold bits. A draw replaces unheld cards left to right.
# The 1-chip stake is taken at deal time, hints are limited to two
# per run, and next/reset stay locked until the run ends so a dealt
# hand cannot be peeked at and abandoned. The final hand pays a
# +2 gilded bonus on a straight or better.
import lib.RocText
import rng.Rng
import kit.Tape
import primitives.Cohort

Model : {
    seed : U64, rng : U64, chips : U64, rounds : U64,
    cards : List(U64), reserve : List(U64), active : Bool,
    choice : U64, pick : U64, kept : U64, logbook : Str,
    hints : U64, note : U64,
    difficulty : Str,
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
    choice: 0, pick: 0, kept: 0, logbook: "", hints: 0, note: 0,
    difficulty: "normal",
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

# Stake is taken here, not at draw, so a dealt hand is never free
# to inspect. Step only deals while in progress with chips >= 1.
deal : Model -> Model
deal = |m| {
    hand = shoe(m.rng, 10)
    {
        ..m, cards: List.sublist(hand.cards, { start: 0, len: 5 }),
        reserve: List.drop_first(hand.cards, 5), rng: hand.rng,
        active: Bool.True, kept: 0, chips: m.chips - 1, note: 0,
        logbook: "${m.logbook}00",
    }
}

# Final-hand escalation: a straight or better on hand five earns
# +2 on top of the pay table. Derived from rounds/rank, so snapshot
# replay reproduces it with no extra logbook entries.
gilded_bonus : U64, U64 -> U64
gilded_bonus = |rounds, r| if rounds == 4 and r >= 5 { 2 } else { 0 }

draw : Model -> Model
draw = |m| {
    result = List.fold(weights, { cards: [], used: 0 }, |acc, bit| {
        keep = held(m.pick, bit)
        card = if keep { (List.get(m.cards, List.len(acc.cards)) ?? 0) } else { (List.get(m.reserve, acc.used) ?? 0) }
        { cards: List.append(acc.cards, card), used: if keep { acc.used } else { acc.used + 1 } }
    })
    r = rank(result.cards)
    paid = award(r) + gilded_bonus(m.rounds, r)
    {
        ..m, cards: result.cards, reserve: [], active: Bool.False,
        chips: m.chips + paid, rounds: m.rounds + 1,
        kept: m.pick, choice: 0, pick: 0, note: 0,
        logbook: "${m.logbook}${digit(m.choice)}${digit(m.pick)}",
    }
}

# Word/button aliases canonicalise before any tape or logbook entry
# is made. The Buttons row shows the exact lowercase commands below;
# capitals are also accepted from a text box or terminal. Deal and
# draw are distinct commands: typing one in the wrong phase is
# refused with a note instead of silently doing the other. Only the
# context key x/play/enter deals or draws as appropriate.
normalize : Str -> Str
normalize = |ev|
    if ev == "left" or ev == "Left" or ev == "LEFT" or ev == "A" { "a" }
    else if ev == "right" or ev == "Right" or ev == "RIGHT" or ev == "D" { "d" }
    else if ev == "hold" or ev == "Hold" or ev == "HOLD" or ev == "Z" { "z" }
    else if ev == "hold1" or ev == "Hold1" or ev == "HOLD1" { "1" }
    else if ev == "hold2" or ev == "Hold2" or ev == "HOLD2" { "2" }
    else if ev == "hold3" or ev == "Hold3" or ev == "HOLD3" { "3" }
    else if ev == "hold4" or ev == "Hold4" or ev == "HOLD4" { "4" }
    else if ev == "hold5" or ev == "Hold5" or ev == "HOLD5" { "5" }
    else if ev == "deal" or ev == "Deal" or ev == "DEAL" { "deal" }
    else if ev == "draw" or ev == "Draw" or ev == "DRAW" { "draw" }
    else if ev == "play" or ev == "Play" or ev == "PLAY"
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
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, _pid, ev| step(m, normalize(ev))

# Toggle the hold at one card index and park the cursor there.
toggle_at : Model, U64 -> Model
toggle_at = |m, i| {
    bit = (List.get(weights, i) ?? 0)
    mask = if held(m.pick, bit) { m.pick - bit } else { m.pick + bit }
    { ..select_at(m, i, mask), note: 0 }
}

known : Str -> Bool
known = |ev| List.contains(
    ["a", "d", "z", "h", "x", "n", "deal", "draw", "reset", "1", "2", "3", "4", "5"], ev)

# Next/reset are live only before the first deal and after the run
# ends; mid-run they are refused so a dealt hand cannot be peeked at
# and abandoned for a fresh seed. Hints are capped at two per run
# and a hint that already matches the holds spends nothing. Every
# refused or unknown command leaves a note the view explains.
step : Model, Str -> Model
step = |m, ev|
    if !known(ev) { { ..m, note: 1 } }
    else if ev == "reset" or ev == "n" {
        if outcome(m) != "in_progress" or List.is_empty(m.cards) {
            if ev == "reset" { init(m.seed) } else { init(m.seed + 1) }
        } else { { ..m, note: 9 } }
    }
    else if outcome(m) != "in_progress" { { ..m, note: 5 } }
    else if ev == "deal" { if m.active { { ..m, note: 2 } } else { deal(m) } }
    else if ev == "draw" { if m.active { draw(m) } else { { ..m, note: 3 } } }
    else if ev == "x" { if m.active { draw(m) } else { deal(m) } }
    else if !m.active { { ..m, note: 4 } }
    else if ev == "h" {
        if hint_pick(m) == m.pick { { ..m, note: 7 } }
        else if m.hints >= 2 { { ..m, note: 8 } }
        else { { ..select_at(m, m.choice, hint_pick(m)), hints: m.hints + 1, note: 6 } }
    }
    else if ev == "a" { { ..select_at(m, (m.choice + 4) % 5, m.pick), note: 0 } }
    else if ev == "d" { { ..select_at(m, (m.choice + 1) % 5, m.pick), note: 0 } }
    else if ev == "z" { toggle_at(m, m.choice) }
    else if ev == "1" { toggle_at(m, 0) }
    else if ev == "2" { toggle_at(m, 1) }
    else if ev == "3" { toggle_at(m, 2) }
    else if ev == "4" { toggle_at(m, 3) }
    else { toggle_at(m, 4) }

# Signed chip change against the five-chip start, for score feedback.
net_text : U64 -> Str
net_text = |chips|
    if chips >= 5 { "+${(chips - 5).to_str()}" } else { "-${(5 - chips).to_str()}" }

held_count : U64 -> U64
held_count = |mask| List.len(List.keep_if(weights, |bit| held(mask, bit)))

# Smallest paying hand whose return reaches a needed chip return.
# On the final hand the +2 gilded bonus lifts straight-or-better
# returns (straight 6, flush 8, house 11, four 27, straight flush 52).
need_label : U64, Bool -> Str
need_label = |need, final|
    if need <= 1 { "Jacks or better" }
    else if need == 2 { "Two pair" }
    else if need == 3 { "Three of a kind" }
    else if final and need <= 6 { "Straight" }
    else if need == 4 { "Straight" }
    else if final and need <= 8 { "Flush" }
    else if need <= 6 { "Flush" }
    else if final and need <= 11 { "Full house" }
    else if need <= 9 { "Full house" }
    else if final and need <= 27 { "Four of a kind" }
    else if need <= 25 { "Four of a kind" }
    else if final and need <= 52 { "Straight flush" }
    else if need <= 50 { "Straight flush" }
    else { "Royal flush" }

# Final-chip grades. Silver is the seed-zero route (7); Gold needs a
# full house or better somewhere, Gilded a four of a kind or two
# big hands, so every grade is reachable inside five hands.
grade_label : U64 -> Str
grade_label = |chips|
    if chips >= 15 { "Gilded" }
    else if chips >= 10 { "Gold" }
    else if chips >= 7 { "Silver" }
    else if chips == 6 { "Bronze" }
    else if chips == 5 { "Draw" }
    else { "Bust" }

grade_key : U64 -> Str
grade_key = |chips|
    if chips >= 15 { "gilded" }
    else if chips >= 10 { "gold" }
    else if chips >= 7 { "silver" }
    else if chips == 6 { "bronze" }
    else if chips == 5 { "draw" }
    else { "bust" }

# Escalation feedback derived from chips and hands left: the return
# still needed to finish above five, a DANGER call on the final hand
# or a short stack, and a clinch once losing out still finishes ahead.
pressure : Model -> Str
pressure = |m|
    if outcome(m) != "in_progress" { "" }
    else {
        remaining = 5 - m.rounds
        # The active hand's stake is already paid, so only the
        # undealt hands still owe a chip each.
        stakes_left = if m.active { remaining - 1 } else { remaining }
        if m.chips > 5 + stakes_left {
            "WIN CLINCHED: even losing every hand left finishes above 5"
        } else {
            need = 6 + stakes_left - m.chips
            if remaining == 1 {
                "DANGER final hand: need ${need_label(need, Bool.True)} (${need.to_str()} back, gilded bonus counts) to win, ${(need - 1).to_str()} back only draws"
            } else if m.chips <= 2 {
                "DANGER short stack: need ${need.to_str()} back over ${remaining.to_str()} hands to finish above 5"
            } else {
                "Need ${need.to_str()} back over ${remaining.to_str()} hands to finish above 5"
            }
        }
    }

# Feedback for refused/unknown commands and hint spending. Codes
# ride in the snapshot suffix so a restored view explains itself.
note_text : Model -> Str
note_text = |m|
    if m.note == 1 { "Note: unknown command - type one of the Buttons below exactly.\n" }
    else if m.note == 2 { "Note: already dealt - draw settles this hand.\n" }
    else if m.note == 3 { "Note: nothing to draw yet - deal first.\n" }
    else if m.note == 4 { "Note: move/hold/hint need a dealt hand - deal first.\n" }
    else if m.note == 5 { "Note: run over - next for a fresh seed or reset to replay this one.\n" }
    else if m.note == 6 { "Note: hint applied (${m.hints.to_str()} of 2 used) - toggle holds or draw.\n" }
    else if m.note == 7 { "Note: hint already matches your holds - no hint spent.\n" }
    else if m.note == 8 { "Note: hints exhausted (2 used) - choose holds yourself.\n" }
    else if m.note == 9 { "Note: finish this run first - next/reset unlock after hand 5.\n" }
    else { "" }

# Verbatim state-aware buttons: every label is an exact typed
# command that is live right now, so the default-controls deck, a
# text box and a terminal all drive the same step function.
buttons : Model -> Str
buttons = |m|
    if outcome(m) != "in_progress" { "Buttons: next | reset" }
    else if m.active {
        hint = if m.hints < 2 { " | hint" } else { "" }
        "Buttons: left | right | hold | hold1 | hold2 | hold3 | hold4 | hold5${hint} | draw"
    }
    else if List.is_empty(m.cards) { "Buttons: deal | next | reset" }
    else { "Buttons: deal" }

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
        if empty { "No hand dealt yet. Jacks or better pays; the 1-chip stake is taken on deal." }
        else if m.active {
            pat_pay = award(r) + gilded_bonus(m.rounds, r)
            pat = if pat_pay > 0 { "  pays ${pat_pay.to_str()} if held pat" } else { "" }
            "Hand  ${label(r)}  held ${held_count(m.pick).to_str()}/5  hints left ${(if m.hints >= 2 { 0 } else { 2 - m.hints }).to_str()}${pat}"
        } else {
            # A settled fifth hand is rounds == 5, so its bonus was
            # decided at rounds == 4.
            paid = award(r) + (if m.rounds == 5 { gilded_bonus(4, r) } else { 0 })
            bonus = if paid > award(r) { " incl. +2 gilded bonus" } else { "" }
            net = if paid >= 1 { "+${(paid - 1).to_str()}" } else { "-1" }
            "${label(r)}  returns ${paid.to_str()}${bonus} (net ${net})  score ${m.chips.to_str()} chips"
        }
    breaking = m.active and r >= 5 and m.pick != 31
    alert =
        if breaking { "DANGER: this draw breaks a made ${label(r)} - hold all five (hint) to keep it\n" }
        else if pressure(m) != "" { "${pressure(m)}\n" }
        else { "" }
    goal = "GOAL: finish 5 hands above 5 chips - 6+ wins, 5 draws, under 5 loses. Final hand straight or better earns a +2 gilded bonus."
    grade =
        if result != "in_progress" { "GRADE: ${grade_label(m.chips)} (${m.chips.to_str()} chips) - Bronze 6, Silver 7-9, Gold 10-14, Gilded 15+" }
        else { "Grades: Bronze 6, Silver 7-9, Gold 10-14, Gilded 15+ final chips" }
    prompt =
        if result == "won" { "YOU WIN with ${m.chips.to_str()} chips (net ${net_text(m.chips)}) - type next for a fresh seed or reset to replay this one" }
        else if result == "draw" { "DRAW at ${m.chips.to_str()} chips - type next for a fresh seed or reset to replay this one" }
        else if result == "lost" { "YOU LOSE with ${m.chips.to_str()} chips (net ${net_text(m.chips)}) - type next for a fresh seed or reset to replay this one" }
        else if m.active { "Type left/right to move ^, hold or hold1-hold5 to toggle H, hint for suggested holds, draw to settle" }
        else if empty { "Type deal to start the run (1 chip stake)" }
        else { "Type deal for the next hand (1 chip stake)" }
    "${head}\n${goal}\n${grade}\n${cards}\n${locks}\n${cursor}\n${status}\n${alert}${note_text(m)}${prompt}\n${buttons(m)}\nJJ+ 1  Two pair 2  Trips 3\nRun 4  Flush 6  House 9  Four 25\nStraight flush 50  Royal 250"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

# An active final hand may sit at 0 chips (stake already paid);
# it is still in progress until the draw settles it.
outcome : Model -> Str
outcome = |m|
    if m.rounds < 5 and (m.active or m.chips >= 1) { "in_progress" }
    else if m.chips > 5 { "won" }
    else if m.chips == 5 { "draw" }
    else { "lost" }

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |id_ce_rem, id_ce_needle, id_ce_diff, id_ce_acc|
    match Str.split_first(id_ce_rem, id_ce_needle) {
        Err(_) => "${id_ce_acc}${id_ce_rem}"
        Ok(id_ce_parts) => {
            id_ce_after = Str.trim_start(id_ce_parts.after)
            id_ce_bytes = Str.to_utf8(id_ce_after)
            id_ce_parsed = id_scan_u64_digits(id_ce_bytes, 0, 0)
            if id_ce_parsed.digits == 0 {
                id_scale_json_u64_all(id_ce_parts.after, id_ce_needle, id_ce_diff, "${id_ce_acc}${id_ce_parts.before}${id_ce_needle}")
            } else {
                id_ce_scaled = Cohort.difficulty_score_bonus(id_ce_parsed.value, id_ce_diff)
                id_ce_rest = match Str.from_utf8(List.drop_first(id_ce_bytes, id_ce_parsed.digits)) {
                    Ok(id_ce_s) => id_ce_s
                    Err(_) => ""
                }
                id_scale_json_u64_all(id_ce_rest, id_ce_needle, id_ce_diff, "${id_ce_acc}${id_ce_parts.before}${id_ce_needle}${U64.to_str(id_ce_scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                id_ce_digit = (b - 48).to_u64()
                id_ce_next = if acc > 1844674407370955160 { acc } else { acc * 10 + id_ce_digit }
                id_scan_u64_digits(bytes, idx + 1, id_ce_next)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    result = outcome(m)
    chips = m.chips.to_str()
    rounds = m.rounds.to_str()
    "{\"chips\":${chips},\"rounds\":${rounds},\"grade\":\"${grade_key(m.chips)}\",\"app_result\":{\"app_id\":\"gilded-draw\",\"result_kind\":\"completion\",\"players\":[\"guest\"],\"outcome\":\"${result}\",\"score\":${chips},\"summary\":\"${chips} fictional chips, ${result}\"}}"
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

# G2 appends hints-used and note-code digits to the legacy G1 body.
# G1 strings still restore (hints reset to 0, no note); re-snapshot
# equality in the matching version rejects forged selectors, logbook
# pairs, and out-of-range hint/note digits (clamped before compare).
snapshot_v1 : Model -> Str
snapshot_v1 = |m| {
    seed = m.seed + 10000000000
    "G1${seed.to_str()}${digit(m.choice)}${digit(m.pick)}${m.logbook}"
}

snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |id_ce_raw, id_ce_difficulty| {
    id_ce_d = Cohort.normalize_difficulty(id_ce_difficulty)
    if id_ce_d == "normal" {
        id_ce_raw
    } else {
        id_ce_trimmed = Str.trim(id_ce_raw)
        if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
            if Str.contains(id_ce_trimmed, "\"difficulty\":") {
                id_ce_raw
            } else {
                id_ce_prefix = Str.drop_suffix(id_ce_trimmed, "}")
                id_ce_sep = if Str.trim(id_ce_prefix) == "{" { "" } else { "," }
                "${id_ce_prefix}${id_ce_sep}\"difficulty\":\"${id_ce_d}\"}"
            }
        } else if Str.contains(id_ce_raw, "|diff=") {
            id_ce_raw
        } else {
            "${id_ce_raw}|diff=${id_ce_d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |id_ce_raw| {
    id_ce_trimmed = Str.trim(id_ce_raw)
    if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
        match Str.split_last(id_ce_trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(id_ce_val) => Cohort.normalize_difficulty(id_ce_val.before)
                }
        }
    } else {
        match Str.split_last(id_ce_raw, "|diff=") {
            Err(_) => "normal"
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(id_ce_parts.after)
                    Ok(id_ce_val) => Cohort.normalize_difficulty(id_ce_val.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |id_ce_raw| {
    id_ce_trimmed = Str.trim(id_ce_raw)
    if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
        match Str.split_last(id_ce_trimmed, ",\"difficulty\":\"") {
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "\"") {
                    Ok(id_ce_rest) => if id_ce_rest.after == "}" { "${id_ce_parts.before}}" } else { id_ce_raw }
                    Err(_) => id_ce_raw
                }
            Err(_) =>
                match Str.split_last(id_ce_trimmed, "{\"difficulty\":\"") {
                    Ok(id_ce_parts) =>
                        if id_ce_parts.before == "" {
                            match Str.split_first(id_ce_parts.after, "\"") {
                                Ok(id_ce_rest) => if id_ce_rest.after == "}" { "{}" } else { id_ce_raw }
                                Err(_) => id_ce_raw
                            }
                        } else {
                            id_ce_raw
                        }
                    Err(_) => id_ce_raw
                }
        }
    } else {
        match Str.split_last(id_ce_raw, "|diff=") {
            Err(_) => id_ce_raw
            Ok(id_ce_parts) => id_ce_parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m| {
    seed = m.seed + 10000000000
    "G2${seed.to_str()}${digit(m.choice)}${digit(m.pick)}${m.logbook}${digit(m.hints)}${digit(m.note)}"
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, i| match List.get(bytes, i) {
    Ok(b) => b
    Err(_) => 0
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    version = byte_at(bytes, 1)
    body = if version == 50 { 17 } else { 15 }
    if byte_at(bytes, 0) != 71 or (version != 49 and version != 50)
        or n < body or n > body + 20 or n % 2 != 1 {
        init(0)
    } else {
        ids = List.map_with_index(List.repeat("", (n - body) / 2), |_v, i| i)
        replay = List.fold(ids, init(seed_value(bytes)), |m, i| {
            chosen = select_at(m, number(bytes, 15 + i * 2), number(bytes, 16 + i * 2))
            update(chosen, 1, "x")
        })
        hints = if version == 50 { number(bytes, n - 2) } else { 0 }
        note = if version == 50 { number(bytes, n - 1) } else { 0 }
        candidate = {
            ..select_at(replay, number(bytes, 13), number(bytes, 14)),
            hints: if hints > 2 { 2 } else { hints },
            note: if note > 9 { 9 } else { note },
        }
        matches = if version == 50 { snapshot(candidate) == s } else { snapshot_v1(candidate) == s }
        if matches { candidate } else { init(0) }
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
expect update(finish, 0, "tick").note == 1 and play(finish, "axdz").note == 5
    and play(finish, "axdz").chips == 7 and play(finish, "axdz").rounds == 5
expect update(finish, 1, "reset") == init(0)
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}xx") == init(0)
expect restore("bad") == init(0) and restore("ZZ1000000000000") == init(0)
expect {
    pending = play(init(2147483645), "xdz")
    restore(snapshot(pending)) == pending and update(pending, 1, "reset").note == 9
        and update(pending, 1, "reset").cards == pending.cards
}
expect update(init(1), 1, "tick").note == 1 and update(init(0), 1, "?").note == 1
    and Str.contains(view(update(init(0), 1, "?")), "Note: unknown command")

expect rank(finish.cards) == 4 and finish.kept == 7

# Lane SA: hint holds the pair of aces on the seed-zero deal; next run.
expect update(play(init(0), "x"), 1, "hint").pick != 0
    and update(play(init(0), "x"), 1, "right") == update(play(init(0), "x"), 1, "d")
    and Str.contains(view(play(init(0), "x")), "Buttons: left | right | hold | hold1")
    and update({ ..init(0), rounds: 5, chips: 7 }, 1, "next") == init(1)

# Lane VY expects (next/reset locking supersedes next_abandons_mid_run
# in lane ZA below). Names: lose_to_completion, capitals_tape_wins,
# word_and_button_casings, hint_keeps_draws, danger_and_clinch_view.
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
    and normalize("Deal") == "deal" and normalize("DRAW") == "draw"
    and normalize("Next") == "n" and normalize("Reset") == "reset"
    and update(update(update(init(0), 1, "Deal"), 1, "Right"), 1, "Hold") == play(init(0), "xdz")
    and Str.contains(view(init(0)), "Buttons: deal | next | reset")
# hint_keeps_draws: a four-flush (with a low pair) and a four-card
# straight draw are held whole, not broken for high cards.
expect hint_pick({ ..init(0), cards: [1, 2, 4, 6, 14] }) == 15
    and hint_pick({ ..init(0), cards: [4, 18, 32, 46, 12] }) == 15
# danger_and_clinch_view: final-hand need, clinch, and breaking a
# made hand are all called out in the view.
expect Str.contains(view({ ..init(0), rounds: 4, chips: 5 }), "DANGER final hand: need Two pair")
    and Str.contains(view({ ..init(0), rounds: 4, chips: 9 }), "WIN CLINCHED")
    and Str.contains(view({ ..play(init(0), "x"), cards: [1, 15, 29, 43, 5] }), "DANGER: this draw breaks a made Straight")
# next_locked_mid_run: Next/Reset cannot abandon a dealt hand;
# they unlock again before the first deal and after hand five.
expect update(play(init(0), "x"), 1, "Next").note == 9
    and update(play(init(0), "x"), 1, "next").cards == play(init(0), "x").cards
    and update(init(0), 1, "next") == init(1)
    and update(finish, 1, "next") == init(1)

# Lane ZA expects: button-only win/lose, deal/draw distinction,
# stake at deal, hint budget, state-aware Buttons, GOAL/grade lines,
# final-hand gilded bonus, legacy G1 snapshot, direct holds.
# button_only_win: the seed-zero route using only Buttons labels.
expect List.fold(
    ["deal", "right", "hold", "left", "left", "hold", "draw", "deal", "draw",
     "deal", "draw", "deal", "draw", "deal", "hold", "right", "hold", "right",
     "hold", "draw"],
    init(0), |m, w| update(m, 1, w)) == finish
# button_only_lose: deal/draw five times discarding everything.
expect {
    lose = List.fold(
        ["deal", "draw", "deal", "draw", "deal", "draw", "deal", "draw", "deal", "draw"],
        init(0), |m, w| update(m, 1, w))
    lose.rounds == 5 and lose.chips == 3 and outcome(lose) == "lost"
        and Str.contains(view(lose), "GRADE: Bust")
        and Str.contains(view(lose), "Buttons: next | reset")
        and update(lose, 1, "next") == init(1)
}
# deal_draw_distinct_and_stake: wrong-phase deal/draw are refused
# with notes and settle nothing; the stake leaves at deal time and
# the pair of aces on hand one returns it.
expect update(init(0), 1, "draw").note == 3 and update(init(0), 1, "draw").chips == 5
    and update(play(init(0), "x"), 1, "deal").note == 2
    and update(play(init(0), "x"), 1, "deal").rounds == 0
    and play(init(0), "x").chips == 4
    and play(init(0), "xdzaazx").chips == 5 and play(init(0), "xdzaazx").rounds == 1
# hint_budget: two hints per run, a matching hint spends nothing,
# the third is refused, and hints/note survive a snapshot round trip.
expect {
    dealt = play(init(0), "x")
    h1 = update(dealt, 1, "hint")
    h2 = update(update(h1, 1, "hold1"), 1, "hint")
    h3 = update(update(h2, 1, "hold1"), 1, "hint")
    h1.hints == 1 and h1.note == 6 and update(h1, 1, "hint").note == 7
        and update(h1, 1, "hint").hints == 1
        and h2.hints == 2 and h2.pick == h1.pick
        and h3.note == 8 and h3.hints == 2 and h3.pick != h2.pick
        and restore(snapshot(h2)) == h2
        and !Str.contains(view(h2), "| hint")
}
# buttons_state_aware: only live exact commands are offered.
expect Str.contains(view(init(0)), "Buttons: deal | next | reset")
    and !Str.contains(view(init(0)), "hold1")
    and Str.contains(view(play(init(0), "x")), "hold5 | hint | draw")
    and !Str.contains(view(play(init(0), "x")), "| next")
    and Str.contains(view(play(init(0), "xx")), "Buttons: deal\n")
    and Str.contains(view(finish), "Buttons: next | reset")
    and !Str.contains(view(finish), "Buttons: deal")
# goal_and_grade_lines: GOAL/grades always shown, grade at the end.
expect Str.contains(view(init(0)), "GOAL: finish 5 hands above 5 chips")
    and Str.contains(view(init(0)), "Grades: Bronze 6, Silver 7-9, Gold 10-14, Gilded 15+")
    and Str.contains(view(finish), "GRADE: Silver")
    and Str.contains(records(finish), "\"grade\":\"silver\"")
    and grade_label(6) == "Bronze" and grade_label(10) == "Gold"
    and grade_label(15) == "Gilded" and grade_label(5) == "Draw"
# final_gilded_bonus: a pat straight on hand five returns 4 + 2,
# and the final-hand DANGER line prices the bonus in.
expect {
    pat = { ..init(0), rounds: 4, chips: 4, cards: [1, 15, 29, 43, 5],
        reserve: [], active: Bool.True, pick: 31 }
    settled = update(pat, 1, "draw")
    settled.chips == 10 and settled.rounds == 5 and outcome(settled) == "won"
        and Str.contains(view(settled), "incl. +2 gilded bonus")
        and Str.contains(view(settled), "GRADE: Gold")
        and Str.contains(view({ ..init(0), rounds: 4, chips: 2 }), "need Straight (5 back")
}
# legacy_snapshot: the pre-ZA G1 string for the seed-zero finish
# still restores to that finish; new snapshots are G2 with the
# hints/note suffix, and forged suffix digits are rejected.
expect restore("G11000000000000004I0000000000000027") == finish
    and snapshot(finish) == "G21000000000000004I000000000000002700"
    and restore("G21000000000000004I000000000000002790") == init(0)
    and restore("G21000000000000004I00000000000000270A") == init(0)
# direct_holds_and_invalid: hold1-hold5 toggle without cursor travel;
# unknown and wrong-phase commands explain themselves, changing
# nothing else.
expect update(play(init(0), "x"), 1, "hold3").choice == 2
    and update(play(init(0), "x"), 1, "hold3").pick == 4
    and update(update(play(init(0), "x"), 1, "hold3"), 1, "hold3").pick == 0
    and normalize("Hold5") == "5"
    and update(play(init(0), "x"), 1, "bogus").note == 1
    and update(play(init(0), "x"), 1, "bogus").cards == play(init(0), "x").cards
    and update(init(0), 1, "hold").note == 4
    and update(init(0), 1, "left").note == 4

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    id_ce_sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(id_ce_sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(id_ce_sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(id_ce_sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
