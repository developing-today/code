# Five hands a shoe. Winning raises stake/target and the dealer hits
# soft 17 from shoe 2; drawing retries, losing eases. Natural pays 3:2.
import lib.RocText
import lib.Pointer
import lib.RocJson
import rng.Rng
import kit.Tape
import primitives.Cohort

Model : {
    seed : U64, rng : U64, chips : U64, rounds : U64,
    player : List(U64), dealer : List(U64), reserve : List(U64),
    active : Bool, status : Str, logbook : Str, shoe : U64, err : Str,
    bet : U64, resets : U64, wins : U64, losses : U64, pushes : U64,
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
    rank = text_at(["A", "2", "3", "4", "5", "6", "7", "8", "9", "T", "J", "Q", "K"], c % 13)
    suit = text_at(["C", "D", "H", "S"], c / 13)
    "${rank}${suit}"
}

faces : List(U64) -> Str
faces = |cards| Str.join_with(List.map(cards, face), " ")

init : U64 -> Model
init = |seed| { difficulty: "normal",
    seed: seed % 2147483646, rng: seed % 2147483646 + 1, chips: 10, rounds: 0,
    player: [], dealer: [], reserve: [], active: Bool.False,
    status: "Get closer to 21 than the dealer. Finish 5 hands above 10 chips.",
    logbook: "", shoe: 0, err: "", bet: 1, resets: 0, wins: 0, losses: 0, pushes: 0,
}

# Count aces as one, then promote exactly one ace when it fits.
total : List(U64) -> U64
total = |hand| {
    low = List.fold(hand, 0, |n, c| n + (if c % 13 >= 9 { 10 } else { c % 13 + 1 }))
    if low <= 11 and List.any(hand, |c| c % 13 == 0) { low + 10 } else { low }
}

base_stake : Model -> U64
base_stake = |m| 2 + m.shoe

# The player may press the bet to double the base stake before a deal
# (button b); it falls back to 1x after every hand, so pressing is a
# fresh risk decision each hand, never a stuck setting.
stake : Model -> U64
stake = |m| base_stake(m) * m.bet

can_bet : Model -> Bool
can_bet = |m| m.bet == 2 or m.chips >= 2 * base_stake(m)

# The bar rises with the stake: shoe 1 finishes above 10, shoe 2 above
# 15, and so on, so carrying a fat bankroll into the next shoe is not
# already a win.
target : Model -> U64
target = |m| 10 + 5 * m.shoe

grade_raw : Model -> Str
grade_raw = |m|
    if m.chips >= target(m) + 10 { "S" }
    else if m.chips >= target(m) + 6 { "A" }
    else if m.chips > target(m) { "B" }
    else if m.chips == target(m) { "C" }
    else if m.chips + 4 >= target(m) { "D" }
    else { "F" }

# Reset refunds a fresh bankroll, so it caps the grade: S/A need a
# no-reset session, and cycling resets for a kind shuffle caps at C.
grade : Model -> Str
grade = |m| {
    raw = grade_raw(m)
    if m.resets >= 3 and (raw == "S" or raw == "A" or raw == "B") { "C" }
    else if m.resets >= 1 and (raw == "S" or raw == "A") { "B" }
    else { raw }
}

soft : List(U64) -> Bool
soft = |hand| {
    low = List.fold(hand, 0.U64, |n, c| n + (if c % 13 >= 9 { 10 } else { c % 13 + 1 }))
    low <= 11 and List.any(hand, |c| c % 13 == 0)
}

natural : List(U64) -> Bool
natural = |hand| List.len(hand) == 2 and total(hand) == 21

settle : Model, U64 -> Model
settle = |m, wager| {
    p = total(m.player)
    # The dealer never peeks: draws are forced by the visible rule
    # alone (stand on 17; hit soft 17 from shoe 2 up, as escalated).
    dealer =
        if p > 21 or natural(m.player) { m.dealer }
        else { List.fold(m.reserve, m.dealer, |hand, c| if total(hand) < 17 or (m.shoe >= 1 and total(hand) == 17 and soft(hand)) { List.append(hand, c) } else { hand }) }
    d = total(dealer)
    both = natural(m.player) and natural(dealer)
    lost = p > 21 or (d <= 21 and d > p)
    push = both or (p == d and !natural(m.player) and !natural(dealer))
    gain = if natural(m.player) { wager + wager / 2 } else { wager }
    chips = if push { m.chips } else if lost { m.chips - wager } else { m.chips + gain }
    status =
        if push { "Push ${p.to_str()} vs ${d.to_str()} / wager returned" }
        else if p > 21 { "Bust ${p.to_str()} vs ${d.to_str()}  -${wager.to_str()}" }
        else if lost { "Dealer wins ${p.to_str()} vs ${d.to_str()}  -${wager.to_str()}" }
        else if natural(m.player) { "Blackjack! ${p.to_str()} vs ${d.to_str()}  +${gain.to_str()}" }
        else if d > 21 { "Dealer bust ${p.to_str()} vs ${d.to_str()}  +${gain.to_str()}" }
        else { "You win ${p.to_str()} vs ${d.to_str()}  +${gain.to_str()}" }
    {
        ..m, rounds: m.rounds + 1, dealer: dealer, reserve: [], status: status,
        active: Bool.False, chips: chips, err: "", bet: 1,
        wins: if !push and !lost { m.wins + 1 } else { m.wins },
        losses: if lost and !push { m.losses + 1 } else { m.losses },
        pushes: if push { m.pushes + 1 } else { m.pushes },
    }
}

# Eleven cards is the longest possible non-busted player hand:
# four aces, four twos and three threes already total 21.
deal : Model -> Model
deal = |m| {
    hand = shoe(m.rng, 22)
    c = hand.cards
    player = [(List.get(c, 0) ?? 0), (List.get(c, 2) ?? 0)]
    dealer = [(List.get(c, 1) ?? 0), (List.get(c, 3) ?? 0)]
    next = {
        ..m, active: Bool.True, rng: hand.rng, player: player, dealer: dealer,
        reserve: List.drop_first(c, 4),
        status: "Stake ${stake(m).to_str()} / dealer ${if m.shoe >= 1 { "hits soft 17" } else { "stands on 17" }} / finish above ${target(m).to_str()}",
        logbook: "${m.logbook}x", err: "",
    }
    if natural(player) or natural(dealer) { settle(next, stake(m)) } else { next }
}

can_double : Model -> Bool
can_double = |m| m.active and List.len(m.player) == 2 and m.chips >= 2 * stake(m)

## The exact commands available right now. The view's Buttons row is
## built from this list verbatim, and update accepts nothing else,
## so no button is ever dead and no command is ever hidden.
# Winning escalates, drawing retries the same shoe, losing eases to
# the shoe below (floor shoe 1) with chips carried over -- a loss
# never raises the stake and target into a death spiral.
next_shoe : Model -> U64
next_shoe = |m|
    if outcome(m) == "won" { m.shoe + 1 }
    else if outcome(m) == "draw" { m.shoe }
    else if m.shoe == 0 { 0 }
    else { m.shoe - 1 }

can_next : Model -> Bool
can_next = |m| outcome(m) != "in_progress" and m.chips >= 2 + next_shoe(m)

buttons : Model -> List(Str)
buttons = |m|
    if outcome(m) != "in_progress" {
        if can_next(m) { ["n", "reset"] } else { ["reset"] }
    } else if !m.active {
        if can_bet(m) { ["x", "b", "reset"] } else { ["x", "reset"] }
    } else if can_double(m) { ["x", "z", "d", "s", "reset"] }
    else if List.len(m.player) == 2 { ["x", "z", "s", "reset"] }
    else { ["x", "z", "reset"] }

# Buttons row layout: "Buttons: " (9 chars) then "[cmd]" cells joined
# by single spaces, on view line 8.
button_at : Model, U64 -> Str
button_at = |m, x| {
    found = List.fold(buttons(m), { start: 9.U64, cmd: "" }, |acc, cmd| {
        width = Str.count_utf8_bytes(cmd) + 2
        {
            start: acc.start + width + 1,
            cmd: if x >= acc.start and x < acc.start + width { cmd } else { acc.cmd },
        }
    })
    found.cmd
}

button_offset : Model, Str -> U64
button_offset = |m, want| {
    found = List.fold(buttons(m), { start: 9.U64, offset: 999.U64 }, |acc, cmd| {
        width = Str.count_utf8_bytes(cmd) + 2
        {
            start: acc.start + width + 1,
            offset: if cmd == want and acc.offset == 999 { acc.start } else { acc.offset },
        }
    })
    found.offset
}

fail : Model, Str -> Model
fail = |m, msg| { ..m, err: msg }

pointer : Model, Str -> Model
pointer = |m, key| match RocJson.decode(key) {
    Ok(doc) => {
        tap = Pointer.read(doc)
        if tap.release and tap.is_click and tap.button == "primary" {
            if tap.y != 8 {
                fail(m, "ERROR: tap a button on the Buttons row.")
            } else if button_at(m, tap.x) == "" {
                fail(m, "ERROR: tap a button on the Buttons row.")
            } else {
                update(m, 1, button_at(m, tap.x))
            }
        } else { m }
    }
    Err(_) => fail(m, "ERROR: malformed tap.")
}

# Typed commands are case-insensitive, ignore whitespace, and accept
# full words; the logbook only ever records the canonical letter.
canon : Str -> Str
canon = |ev| {
    bytes = List.keep_if(Str.to_utf8(ev), |b| b != 32 and b != 9 and b != 13 and b != 10)
    lower = RocText.text_of(List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b }))
    if lower == "deal" or lower == "hit" { "x" }
    else if lower == "stand" { "z" }
    else if lower == "double" { "d" }
    else if lower == "surrender" { "s" }
    else if lower == "bet" or lower == "wager" { "b" }
    else if lower == "next" { "n" }
    else if lower == "r" { "reset" }
    else { lower }
}

reason : Model, Str -> Str
reason = |m, cmd| {
    valid = Str.join_with(buttons(m), " ")
    if cmd == "" { "ERROR: empty command. Use one of: ${valid}" }
    else if cmd == "d" and m.active and List.len(m.player) > 2 {
        "ERROR: double only on your first two cards. Use one of: ${valid}"
    } else if cmd == "d" and m.active {
        "ERROR: double needs ${(2 * stake(m)).to_str()} chips. Use one of: ${valid}"
    } else if cmd == "s" and m.active {
        "ERROR: surrender only on your first two cards. Use one of: ${valid}"
    } else if cmd == "n" and outcome(m) != "in_progress" {
        "ERROR: continuing needs ${(2 + next_shoe(m)).to_str()} chips; reset instead. Use one of: ${valid}"
    } else if cmd == "b" and !m.active and outcome(m) == "in_progress" {
        "ERROR: pressing the bet needs ${(2 * base_stake(m)).to_str()} chips. Use one of: ${valid}"
    } else if cmd == "b" {
        "ERROR: bet only before the deal. Use one of: ${valid}"
    } else { "ERROR: that command is not available now. Use one of: ${valid}" }
}

# Reset is a fresh quarter, not a replay, and it is not free: same
# seed setup and shoe back to the start, the shuffle stream advances
# so the cards are not the identical shoe again, but each reset costs
# a starting chip (floor 6) and caps the grade (see grade), so
# dodging a bad hand or cycling for a kind shuffle cannot farm an
# S/A. Logged as "r" so snapshots replay it exactly.
fresh_chips : Model -> U64
fresh_chips = |m| if m.resets >= 3 { 6 } else { 9 - m.resets }

fresh : Model -> Model
fresh = |m| {
    ..init(m.seed),
    rng: Rng.park_miller_sample(m.rng, 52).rng,
    chips: fresh_chips(m), resets: m.resets + 1,
    logbook: "${m.logbook}r",
    status: "Fresh session: ${fresh_chips(m).to_str()} chips (reset costs a chip; S/A need a no-reset session), fresh shuffle. Finish 5 hands above 10.",
}

apply : Model, Str -> Model
apply = |m, cmd|
    if cmd == "reset" { fresh(m) }
    else if outcome(m) != "in_progress" {
        # Continue: win escalates, draw retries, loss eases (see
        # next_shoe). Chips and the W/L/P record carry over.
        ns = next_shoe(m)
        label =
            if outcome(m) == "won" { "Shoe ${(ns + 1).to_str()} harder" }
            else if outcome(m) == "draw" { "Retry shoe ${(ns + 1).to_str()}" }
            else { "Easier shoe ${(ns + 1).to_str()}" }
        { ..m, shoe: ns, rounds: 0, active: Bool.False, player: [], dealer: [], reserve: [], bet: 1,
          status: "${label} / stake ${(2 + ns).to_str()} a hand / finish above ${(10 + 5 * ns).to_str()}${if ns >= 1 { " / dealer hits soft 17" } else { "" }}",
          logbook: "${m.logbook}n", err: "" }
    }
    else if cmd == "b" {
        pressed = if m.bet == 1 { 2 } else { 1 }
        { ..m, bet: pressed, logbook: "${m.logbook}b", err: "",
          status: "Bet ${(base_stake(m) * pressed).to_str()} chips a hand / finish above ${target(m).to_str()}" }
    }
    else if !m.active { deal(m) }
    else if cmd == "s" {
        # Surrender costs half the stake, rounded up.
        cost = (stake(m) + 1) / 2
        { ..m, rounds: m.rounds + 1, active: Bool.False, reserve: [], chips: m.chips - cost, bet: 1,
          losses: m.losses + 1,
          status: "Surrender ${total(m.player).to_str()} vs ${face(List.get(m.dealer, 0) ?? 0)}  -${cost.to_str()}",
          logbook: "${m.logbook}s", err: "" }
    }
    else if cmd == "z" { settle({ ..m, logbook: "${m.logbook}z" }, stake(m)) }
    else {
        player = List.append(m.player, (List.get(m.reserve, 0) ?? 0))
        hit = {
            ..m, player: player, reserve: List.drop_first(m.reserve, 1),
            logbook: "${m.logbook}${cmd}", err: "",
        }
        if cmd == "d" { settle(hit, 2 * stake(m)) }
        else if total(player) >= 21 { settle(hit, stake(m)) }
        else { hit }
    }

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d, status: "Difficulty: ${d}" }
            Err(_) => m
        }
    } else {
        { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, ev|
    if Str.contains(ev, "{") { pointer(m, ev) }
    else {
        cmd = canon(ev)
        if List.any(buttons(m), |b| b == cmd) { apply(m, cmd) }
        else { fail(m, reason(m, cmd)) }
    }

view : Model -> Str
view = |m| {
    resets_text = if m.resets == 0 { "" } else { "  resets ${m.resets.to_str()}" }
    head = "VELVET 21  shoe ${(m.shoe + 1).to_str()}  ${m.rounds.to_str()}/5  Play chips ${m.chips.to_str()}  stake ${stake(m).to_str()}  W${m.wins.to_str()} L${m.losses.to_str()} P${m.pushes.to_str()}${resets_text}"
    pace =
        if outcome(m) != "in_progress" { "shoe complete" }
        else if m.chips > target(m) { "ahead by ${(m.chips - target(m)).to_str()}, defend it" }
        else { "need +${(target(m) + 1 - m.chips).to_str()} net in ${(5 - m.rounds).to_str()} hands" }
    goal = "GOAL finish 5 hands above ${target(m).to_str()} chips (${pace}; S grade at ${(target(m) + 10).to_str()}+)  DANGER bust over 21, or fall below the ${stake(m).to_str()}-chip stake${if m.shoe >= 1 { "; dealer hits soft 17" } else { "" }}"
    empty = List.is_empty(m.player)
    visible = if m.active { [(List.get(m.dealer, 0) ?? 0)] } else { m.dealer }
    d_label = if empty { "-" } else if m.active { "?" } else { total(visible).to_str() }
    d_cards = if empty { "?? ??" } else if m.active { "${faces(visible)} ??" } else { faces(visible) }
    p_label = if empty { "-" } else if soft(m.player) and m.active { "${total(m.player).to_str()} soft" } else { total(m.player).to_str() }
    p_cards = if empty { "?? ??" } else { faces(m.player) }
    table = "Dealer ${d_label}\n${d_cards}\nYou ${p_label}\n${p_cards}"
    result = outcome(m)
    reset_offer = "reset new session (${fresh_chips(m).to_str()} chips, grade cap ${if m.resets + 1 >= 3 { "C" } else { "B" }})"
    prompt =
        if result == "won" {
            "${result} / grade ${grade(m)}  n next shoe harder (stake ${(base_stake(m) + 1).to_str()}, finish above ${(target(m) + 5).to_str()}, dealer hits soft 17)  ${reset_offer}"
        } else if result == "draw" {
            "${result} / grade ${grade(m)}  n retry this shoe (stake ${base_stake(m).to_str()}, finish above ${target(m).to_str()})  ${reset_offer}"
        } else if result != "in_progress" and can_next(m) {
            "${result} / grade ${grade(m)}  n easier shoe (stake ${(2 + next_shoe(m)).to_str()}, finish above ${(10 + 5 * next_shoe(m)).to_str()})  ${reset_offer}"
        } else if result != "in_progress" { "${result} / grade ${grade(m)}  ${reset_offer}" }
        else if !m.active and can_bet(m) {
            "x deal for ${stake(m).to_str()} chips  b change bet to ${(base_stake(m) * (if m.bet == 1 { 2 } else { 1 })).to_str()}"
        } else if !m.active { "x deal for ${stake(m).to_str()} chips  (pressing the bet needs ${(2 * base_stake(m)).to_str()} chips)" }
        else if can_double(m) { "x hit  z stand  d double for ${(2 * stake(m)).to_str()}  s surrender" }
        else if List.len(m.player) == 2 { "x hit  z stand  s surrender  (double needs ${(2 * stake(m)).to_str()} chips)" }
        else { "x hit  z stand" }
    status = if m.err == "" { m.status } else { "${m.status}  ${m.err}" }
    row = Str.join_with(List.map(buttons(m), |cmd| "[${cmd}]"), " ")
    "${head}\n${goal}\n${table}\n${status}\n${prompt}\nButtons: ${row}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

outcome : Model -> Str
outcome = |m|
    if m.rounds < 5 and m.chips >= stake(m) { "in_progress" }
    else if m.chips > target(m) { "won" }
    else if m.chips == target(m) { "draw" }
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
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    result = outcome(m)
    chips = m.chips.to_str()
    rounds = m.rounds.to_str()
    "{\"chips\":${chips},\"rounds\":${rounds},\"shoe\":${m.shoe.to_str()},\"stake\":${stake(m).to_str()},\"target\":${target(m).to_str()},\"grade\":\"${grade(m)}\",\"resets\":${m.resets.to_str()},\"wins\":${m.wins.to_str()},\"losses\":${m.losses.to_str()},\"pushes\":${m.pushes.to_str()},\"app_result\":{\"app_id\":\"velvet-twenty-one\",\"result_kind\":\"completion\",\"players\":[\"guest\"],\"outcome\":\"${result}\",\"score\":${chips},\"summary\":\"${chips} fictional chips, ${result}, grade ${grade(m)}\"}}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |acc, b| update(acc, 1, b))

seed_value : List(U8) -> U64
seed_value = |bytes| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 2, len: 11 }))) {
    Ok(n) => if n >= 10000000000 { n - 10000000000 } else { 0 }
    Err(_) => 0
}

# Successful commands only (reset logs as "r"). Each deal has at most
# nine hits and one stand. Invalid and trailing events cannot enter a
# canonical log, and restore accepts only a log that replays to itself,
# so a forged snapshot cannot invent chips, cards or a grade. Legacy
# V1 snapshots still restore; "n"/"r" in an old log replay under the
# current easing/reset-cost rules, so their state may differ from the
# day they were saved, but they are never refused as forgeries.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m| {
    seed = m.seed + 10000000000
    "V1${seed.to_str()}${m.logbook}"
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
    if List.len(bytes) < 13 or List.len(bytes) > 4096 {
        init(0)
    } else {
        candidate = play(init(seed_value(bytes)), RocText.text_of(List.drop_first(bytes, 13)))
        if snapshot(candidate) == s { candidate } else { init(0) }
    }
}

# Button-only play for the expects: tap the centre of a named cell.
press : Model, Str -> Model
press = |m, cmd| update(m, 1, Pointer.click("primary", button_offset(m, cmd) + 1, 8))

taps : Model, Str -> Model
taps = |m, keys| Tape.play(m, keys, |acc, b| press(acc, b))

expect total([0, 13, 8]) == 21 and total([0, 13, 8, 9]) == 21 and total([9, 10, 11]) == 30
expect natural([0, 12]) and !natural([0, 13, 8])
# Double after a hit is now a loud ERROR with zero state change (was silent).
expect {
    doubled = play(init(0), "xd")
    late = play(init(0), "xxd")
    doubled.chips == 6 and late.chips == play(init(0), "xx").chips
        and late.logbook == "xx" and Str.contains(late.err, "ERROR")
}
# Standing before the deal likewise errors instead of silently doing nothing.
expect {
    early = play(init(0), "z")
    play(init(0), "xxx").chips == 8 and early.chips == 10 and early.logbook == ""
        and Str.contains(early.err, "ERROR")
}
expect {
    first = play(init(0), "x")
    Str.contains(view(first), "AS ??") and !Str.contains(view(first), "6D") and total(first.player) == 12
}
expect {
    first = play(init(0), "x")
    both = { ..first, player: [0, 12], dealer: [13, 25] }
    # Natural pays 3:2 at any stake (was wager+1: only right at stake 2).
    settle(both, 2).chips == 10 and settle(both, 2).pushes == 1
        and Str.contains(settle(both, 2).status, "Push 21 vs 21")
        and settle({ ..both, dealer: [1, 2] }, 2).chips == 13
        and settle({ ..both, dealer: [1, 2] }, 3).chips == 14
        and settle({ ..both, dealer: [1, 2] }, 4).chips == 16
}

finish = play(init(0), "xxzxzxzxzxz")
expect finish.rounds == 5 and finish.chips == 10 and outcome(finish) == "draw" and grade(finish) == "C"
expect Str.contains(records(finish), "\"score\":10") and Str.contains(records(finish), "\"grade\":\"C\"")
    and Str.contains(records(finish), "\"target\":10")
# Junk at a terminal state errors loudly, changing nothing else (was silent).
expect {
    ticked = update(finish, 0, "tick")
    trailed = play(finish, "axdz")
    Str.contains(ticked.err, "ERROR") and ticked.chips == finish.chips and ticked.logbook == finish.logbook
        and trailed.chips == finish.chips and trailed.rounds == finish.rounds and trailed.logbook == finish.logbook
}
# Reset is a fresh session with a fresh shuffle, not a replay of
# init(0), and it costs a chip; the snapshot still replays it exactly
# via the logged "r".
expect {
    reset = update(finish, 1, "reset")
    reset.chips == 9 and reset.resets == 1 and reset.shoe == 0 and reset.seed == 0 and reset != init(0)
        and reset.logbook == "xxzxzxzxzxzr" and restore(snapshot(reset)) == reset
}
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}xx") == init(0)
expect restore("bad") == init(0) and restore("ZZ1000000000000") == init(0)
# Legacy V1 snapshot text restores to the same finish; forged or
# non-canonical logs (junk letter, uppercase) are refused.
expect restore("V110000000000xxzxzxzxzxz") == finish
    and restore("V110000000000xq") == init(0) and restore("V110000000000X") == init(0)
expect {
    pending = play(init(2147483645), "x")
    reset = update(pending, 1, "reset")
    restore(snapshot(pending)) == pending and reset.seed == 2147483645
        and reset.chips == 9 and reset.logbook == "xr" and restore(snapshot(reset)) == reset
}
expect {
    ticked = update(init(1), 1, "tick")
    queried = update(init(0), 1, "?")
    Str.contains(ticked.err, "ERROR") and ticked.chips == 10 and ticked.logbook == ""
        and Str.contains(queried.err, "ERROR") and queried.chips == 10
}

# Lane QY oracles: surrender, draw retries the same shoe, buttons.
expect play(init(0), "xs").chips == 9 and play(init(0), "xs").rounds == 1 and !play(init(0), "xs").active
    and play(init(0), "xs").losses == 1
expect {
    retry = play(finish, "n")
    retry.shoe == 0 and retry.rounds == 0 and stake(retry) == 2 and target(retry) == 10
        and restore(snapshot(play(retry, "xz"))) == play(retry, "xz")
        and play(finish, "nxs").chips == 9
}
# Buttons row is verbatim and state-aware; dead buttons are gone.
expect Str.contains(view(init(0)), "Buttons: [x] [b] [reset]")
    and Str.contains(view(play(init(0), "x")), "Buttons: [x] [z] [d] [s] [reset]")
    and Str.contains(view(play(init(0), "xx")), "Buttons: [x] [z] [reset]")
    and Str.contains(view(finish), "Buttons: [n] [reset]")
    and Str.contains(view(init(0)), "GOAL") and Str.contains(view(init(0)), "DANGER")
    and soft([0, 5]) and !soft([9, 5])
# Taps land on the row they name; off-row, gap and malformed taps error.
expect update(init(0), 1, Pointer.click("primary", 10, 8)) == play(init(0), "x")
    and press(init(0), "reset") == update(init(0), 1, "reset")
    and Str.contains(update(init(0), 1, Pointer.click("primary", 10, 7)).err, "ERROR")
    and Str.contains(update(init(0), 1, Pointer.click("primary", 12, 8)).err, "ERROR")
    and Str.contains(update(init(0), 1, "{bad").err, "ERROR")

# Win and lose to completion, button-only, matching typed play exactly.
expect {
    won = taps(init(0), "xzxzxzxsxz")
    won == play(init(0), "xzxzxzxsxz") and outcome(won) == "won"
        and won.chips == 11 and grade(won) == "B" and restore(snapshot(won)) == won
}
expect {
    lost = taps(init(0), "xzxdxd")
    lost == play(init(0), "xzxdxd") and outcome(lost) == "lost"
        and lost.chips == 0 and grade(lost) == "F" and buttons(lost) == ["reset"]
        and Str.contains(view(lost), "Buttons: [reset]")
        and Str.contains(update(lost, 1, "n").err, "ERROR")
}
# Case, whitespace and full words canonicalise to the logged letters.
expect update(init(0), 1, " X ") == play(init(0), "x")
    and update(play(init(0), "x"), 1, "HIT") == play(init(0), "xx")
    and update(play(init(0), "x"), 1, "Stand") == play(init(0), "xz")
    and update(finish, 1, "NEXT") == play(finish, "n")
    and update(init(0), 1, "Reset").logbook == "r"
# Junk mid-hand and empty input: loud ERROR, zero state change, and a
# following valid command clears the error.
expect {
    first = play(init(0), "x")
    junk = update(first, 1, "q")
    junk.chips == first.chips and junk.player == first.player and junk.logbook == first.logbook
        and Str.contains(junk.err, "ERROR") and Str.contains(update(first, 1, "").err, "ERROR")
        and update(update(init(0), 1, "q"), 1, "x") == play(init(0), "x")
}
# Double needs the chips and the first two cards; surrender likewise.
expect {
    poor = { ..play(init(0), "x"), chips: 3 }
    hit = play(init(0), "xx")
    Str.contains(view(poor), "Buttons: [x] [z] [s] [reset]")
        and Str.contains(update(poor, 1, "d").err, "ERROR") and update(poor, 1, "d").chips == 3
        and Str.contains(update(hit, 1, "d").err, "ERROR")
        and Str.contains(update(hit, 1, "s").err, "ERROR")
        and update(hit, 1, "s").logbook == "xx"
}
# Grade ladder and the rising target: 13 chips won shoe 1, loses shoe 2.
expect grade({ ..finish, chips: 20 }) == "S" and grade({ ..finish, chips: 16 }) == "A"
    and grade({ ..finish, chips: 11 }) == "B" and grade({ ..finish, chips: 6 }) == "D"
    and grade({ ..finish, chips: 5 }) == "F"
    and outcome({ ..finish, shoe: 1, chips: 13 }) == "lost"
    and outcome({ ..finish, shoe: 1, chips: 16 }) == "won"
# Reset does not deal the identical shoe again.
expect {
    again = play(update(init(0), 1, "reset"), "x")
    again.chips == 9 and again.player != play(init(0), "x").player
        and restore(snapshot(again)) == again
}

# Pressing the bet doubles the stake for one hand only: surrender,
# double and natural all scale, then it falls back to 1x.
expect {
    pressed = play(init(0), "bxs")
    pressed.chips == 8 and pressed.bet == 1 and pressed.logbook == "bxs"
        and restore(snapshot(pressed)) == pressed
        and play(init(0), "bbxs").chips == 9 and play(init(0), "bxd").chips == 2
        and Str.contains(view(play(init(0), "b")), "stake 4")
        and update(init(0), 1, "bet") == play(init(0), "b")
        and update(play(init(0), "b"), 1, "WAGER").logbook == "bb"
}
# Bet needs the chips to cover the pressed stake; extra-arg junk
# ("x z", "hit me", "bet 2") is a loud ERROR with zero state change.
expect {
    poor = { ..init(0), chips: 3 }
    first = play(init(0), "x")
    buttons(poor) == ["x", "reset"] and Str.contains(update(poor, 1, "b").err, "ERROR")
        and update(poor, 1, "b").chips == 3 and update(poor, 1, "b").logbook == ""
        and Str.contains(update(init(0), 1, "x z").err, "ERROR")
        and update(init(0), 1, "x z").logbook == ""
        and Str.contains(update(first, 1, "hit me").err, "ERROR")
        and update(first, 1, "hit me").player == first.player
        and Str.contains(update(init(0), 1, "bet 2").err, "ERROR")
        and Str.contains(update(first, 1, "b").err, "ERROR")
}
# Reset anti-farm: dodging a dealt hand costs a chip and the grade
# cap; cycling resets floors the bankroll at 6 and caps at C.
expect {
    dodge = play(init(0), "xr")
    cycled = play(init(0), "rrrr")
    dodge.chips == 9 and dodge.resets == 1 and restore(snapshot(dodge)) == dodge
        and cycled.chips == 6 and cycled.resets == 4
        and grade({ ..finish, chips: 20, resets: 1 }) == "B"
        and grade({ ..finish, chips: 20, resets: 3 }) == "C"
        and Str.contains(view(finish), "grade cap B")
}
# Loss eases instead of escalating: surrendering out a shoe retries
# it with chips carried; a shoe-3 loss drops to shoe 2 terms.
expect {
    surrendered = play(init(0), "xsxsxsxsxs")
    eased = play(surrendered, "n")
    high = update({ ..finish, shoe: 2, chips: 13 }, 1, "n")
    outcome(surrendered) == "lost" and surrendered.chips == 5
        and buttons(surrendered) == ["n", "reset"]
        and eased.shoe == 0 and eased.chips == 5 and eased.rounds == 0
        and play(surrendered, "nxs").chips == 4
        and high.shoe == 1 and stake(high) == 3 and target(high) == 15 and high.chips == 13
}
# Winning escalates: stake and target rise and the dealer starts
# hitting soft 17, all named in the status and prompt.
expect {
    won = play(init(0), "xzxzxzxsxz")
    harder = play(won, "n")
    harder.shoe == 1 and stake(harder) == 3 and target(harder) == 15 and harder.chips == 11
        and Str.contains(harder.status, "hits soft 17")
        and Str.contains(view(won), "next shoe harder")
        and buttons(harder) == ["x", "b", "reset"]
        and restore(snapshot(harder)) == harder
}
# Dealer fairness: soft 17 stands on shoe 1 and is hit from shoe 2,
# by rule alone; settlement reports both totals and the W/L record.
expect {
    soft17 = { ..play(init(0), "x"), player: [9, 7], dealer: [0, 5], reserve: [1], chips: 10 }
    stood = settle(soft17, 2)
    hit = settle({ ..soft17, shoe: 1 }, 2)
    stood.chips == 12 and List.len(stood.dealer) == 2 and stood.wins == 1
        and Str.contains(stood.status, "You win 18 vs 17  +2")
        and hit.chips == 8 and List.len(hit.dealer) == 3 and hit.losses == 1
}
# No hole-card leak in view or records; pace and W/L/P are public.
expect {
    first = play(init(0), "x")
    after = play(init(0), "xs")
    !Str.contains(records(first), "6D") and Str.contains(view(first), "need +1 net in 5 hands")
        and Str.contains(view(first), "W0 L0 P0")
        and Str.contains(view(after), "W0 L1 P0")
        and Str.contains(view(after), "need +2 net in 4 hands")
        and Str.contains(records(after), "\"losses\":1")
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
