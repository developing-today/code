import lib.RocJson
import rng.Rng
import lib.RocText
import primitives.Cohort

# One player against the house in Craps, with play chips only: the player
# starts with 100 chips and plays until they have doubled them to 200 or
# lost them all. Each round the player puts 10 chips on the pass line or on
# don't pass, then rolls two dice.
#
# The first roll of a round is the come-out roll. Pass wins on 7 or 11 and
# loses on 2, 3 or 12; don't pass wins on 2 or 3, loses on 7 or 11, and
# stands off (a push) on 12. Any other total becomes the point, and the
# player rolls again until the point comes back (pass wins, don't pass
# loses) or a 7 does (don't pass wins, pass loses).
#
# The dice come from a xorshift generator seeded by the host, so a game
# replays the same rolls from the same seed on every peer.
#
# Inputs: "pass" or "dont" to bet, "roll", clicks on the three buttons, and
# "reset".

Model : {
    seed : U64,
    rng : U64,
    bank : U64,
    bet : Str,
    point : U64,
    die_a : U64,
    die_b : U64,
    wins : U64,
    losses : U64,
    note : Str,
    stake : U64,
    streak : I64,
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

stakes : List(U64)
stakes = [10, 20, 50]

goal : U64
goal = 200

## How many wins or losses a snapshot can hold; the tallies stop there.
tally_cap : U64
tally_cap = 99999

init : U64 -> Model
init = |seed| {
    rng = Rng.initialize(seed)
    { difficulty: "normal", seed: seed, rng: rng, bank: 100, bet: "", point: 0, die_a: 0, die_b: 0, wins: 0, losses: 0, note: "", stake: 10, streak: 0 }
}

capped : U64 -> U64
capped = |n| if n > tally_cap tally_cap else n

over : Model -> Bool
over = |model| model.bank == 0 or model.bank >= goal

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
id_cohort_base_update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    if trimmed == "reset" or trimmed == "RESET" {
        init(model.seed)
    } else if over(model) {
        if trimmed == "next" or trimmed == "n" or action_of(trimmed) == "next" { init(model.seed + 1) } else { model }
    } else {
        action = action_of(trimmed)
        if action == "next" {
            model
        } else if action == "stake" and model.bet == "" {
            next_stake = if model.stake == 10 { 20 } else if model.stake == 20 { 50 } else { 10 }
            { ..model, stake: next_stake, note: "" }
        } else if (action == "pass" or action == "dont") and model.bet == "" and model.bank >= model.stake {
            { ..model, bet: action, note: "" }
        } else if action == "roll" and model.bet != "" {
            roll(model)
        } else {
            model
        }
    }
}

## Roll two dice and settle the bet when the round ends: "w" for a win,
## "l" for a loss, "s" for a push, "" while the round goes on.
roll : Model -> Model
roll = |model| {
    first = Rng.roll_six(model.rng)
    second = Rng.roll_six(first.state)
    a = first.face
    b = second.face
    total = a + b
    on_pass = model.bet == "pass"
    outcome =
        if model.point == 0 {
            if total == 7 or total == 11 {
                if on_pass "w" else "l"
            } else if total == 2 or total == 3 {
                if on_pass "l" else "w"
            } else if total == 12 {
                if on_pass "l" else "s"
            } else {
                ""
            }
        } else if total == model.point {
            if on_pass "w" else "l"
        } else if total == 7 {
            if on_pass "l" else "w"
        } else {
            ""
        }
    rolled = { ..model, rng: second.state, die_a: a, die_b: b }
    if outcome == "w" {
        { ..rolled, bank: model.bank + model.stake, wins: capped(model.wins + 1), bet: "", point: 0, note: "w", streak: if model.streak > 0 { model.streak + 1 } else { 1 } }
    } else if outcome == "l" {
        { ..rolled, bank: model.bank - model.stake, losses: capped(model.losses + 1), bet: "", point: 0, note: "l", streak: if model.streak < 0 { model.streak - 1 } else { -1 } }
    } else if outcome == "s" {
        { ..rolled, bet: "", point: 0, note: "s" }
    } else if model.point == 0 {
        { ..rolled, point: total, note: "" }
    } else {
        { ..rolled, note: "" }
    }
}

## The last roll, the buttons, the chips and tallies, the bet and point,
## then what comes next and how the last round ended.
view : Model -> Str
view = |model| {
    total = model.die_a + model.die_b
    dice = if model.die_a == 0 {
        "no roll yet"
    } else {
        "${model.die_a.to_str()} + ${model.die_b.to_str()} = ${total.to_str()}"
    }
    bet = if model.bet == "pass" {
        "pass bet ${model.stake.to_str()}"
    } else if model.bet == "dont" {
        "don't pass bet ${model.stake.to_str()}"
    } else if model.bank < model.stake {
        "stake ${model.stake.to_str()} too big for bank - press stake"
    } else {
        "no bet, stake ${model.stake.to_str()}"
    }
    point = if model.point == 0 "point off" else "point ${model.point.to_str()}"
    status = if over(model) {
        if model.bank >= goal "result=doubled" else "result=bust"
    } else if model.bet != "" {
        "next=roll"
    } else {
        "next=bet"
    }
    note = if model.note == "w" {
        " (won ${model.stake.to_str()})"
    } else if model.note == "l" {
        " (lost ${model.stake.to_str()})"
    } else if model.note == "s" {
        " (push)"
    } else {
        ""
    }
    streak = if model.streak >= 3 {
        " HOT STREAK ${model.streak.to_str()}"
    } else if model.streak <= -3 {
        " cold streak ${model.streak.to_str()}"
    } else if model.bank <= 20 and !(over(model)) {
        " LOW BANK"
    } else {
        ""
    }
    "${dice}\n[pass] [don't] [roll] [stake] [next]\nbank ${model.bank.to_str()} / goal ${goal.to_str()} won ${model.wins.to_str()} lost ${model.losses.to_str()}\n${bet}, ${point}\n${status}${note}${streak}"
}

## This program wants nothing from the host.
wants : Model -> Str
wants = |_model| "{}"

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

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
id_raw_records = |model| {
    finished = over(model)
    outcome = if finished "finished" else "in_progress"
    summary = if model.bank >= goal {
        "Doubled up to ${model.bank.to_str()} chips"
    } else if finished {
        "Bust"
    } else {
        "In progress (${model.bank.to_str()} chips)"
    }
    encode_or_crash(
        RocJson.Object([
            { key: "dice", value: RocJson.Array([RocJson.Number(model.die_a.to_str()), RocJson.Number(model.die_b.to_str())]) },
            { key: "bank", value: RocJson.Number(model.bank.to_str()) },
            { key: "bet", value: RocJson.String(model.bet) },
            { key: "point", value: RocJson.Number(model.point.to_str()) },
            { key: "wins", value: RocJson.Number(model.wins.to_str()) },
            { key: "losses", value: RocJson.Number(model.losses.to_str()) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("craps") },
                    { key: "result_kind", value: RocJson.String("score") },
                    { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "score", value: RocJson.Number(model.bank.to_str()) },
                    { key: "summary", value: RocJson.String(summary) },
                ]),
            },
        ]),
    )
}

## A snapshot is fixed width: the bet (p, d or -), the point as two digits,
## the two dice, the bank as three digits, the wins and losses as five, how
## the last round ended (w, l, s or -), then the generator state and the
## seed as twenty digits each.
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
id_raw_snapshot = |model| {
    bet = if model.bet == "pass" {
        "p"
    } else if model.bet == "dont" {
        "d"
    } else {
        "-"
    }
    note = if model.note == "" "-" else model.note
    stake_code = if model.stake == 20 { "1" } else if model.stake == 50 { "2" } else { "0" }
    streak_code = RocText.zero_pad((model.streak + 50).to_u64_wrap(), 2)
    "${bet}${RocText.zero_pad(model.point, 2)}${model.die_a.to_str()}${model.die_b.to_str()}${RocText.zero_pad(model.bank, 3)}${RocText.zero_pad(model.wins, 5)}${RocText.zero_pad(model.losses, 5)}${note}${RocText.zero_pad(model.rng, 20)}${RocText.zero_pad(model.seed, 20)}${stake_code}${streak_code}"
}

## A snapshot is only taken back if play could leave it: a point only with
## a bet on, both dice rolled or neither, a bank in steps of 10 within the
## game's bounds, and no bet once the game is over. Anything else restores a
## new game.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    bet_code = byte_str(bytes, 0)
    point = number_at(bytes, 1, 2)
    a = digit_at(bytes, 3)
    b = digit_at(bytes, 4)
    bank = number_at(bytes, 5, 3)
    wins = number_at(bytes, 8, 5)
    losses = number_at(bytes, 13, 5)
    note_code = byte_str(bytes, 18)
    rng = number_at(bytes, 19, 20)
    seed = number_at(bytes, 39, 20)
    bet = if bet_code == "p" {
        "pass"
    } else if bet_code == "d" {
        "dont"
    } else {
        ""
    }
    bet_ok = bet_code == "p" or bet_code == "d" or bet_code == "-"
    point_ok = point == 0 or (point >= 4 and point <= 10 and point != 7 and bet != "")
    dice_ok = (a == 0 and b == 0) or (a >= 1 and a <= 6 and b >= 1 and b <= 6)
    stake_code = if List.len(bytes) == 62 { digit_at(bytes, 59) } else { 0 }
    streak_raw = if List.len(bytes) == 62 { number_at(bytes, 60, 2) } else { 50 }
    stake = if stake_code == 1 { 20 } else if stake_code == 2 { 50 } else { 10 }
    bank_ok = bank % 10 == 0 and bank <= 300 and stake_code <= 2 and streak_raw <= 99 and (bet == "" or stake <= bank)
    ended = bank == 0 or bank >= goal
    note_ok = note_code == "-" or note_code == "w" or note_code == "l" or note_code == "s"
    if !(List.len(bytes) == 59 or List.len(bytes) == 62) or !bet_ok or !point_ok or !dice_ok or !bank_ok or !note_ok or rng == 0 or (ended and bet != "") {
        init(0)
    } else {
        note = if note_code == "-" "" else note_code
        { seed: seed, rng: rng, bank: bank, bet: bet, point: point, die_a: a, die_b: b, wins: wins, losses: losses, note: note, stake: stake, streak: streak_raw.to_i64_wrap() - 50, difficulty: "normal" }
    }
}

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "craps attempted to encode an invalid or oversized JSON value"
}

## A non-negative integer field; 255 when absent or not a U64.

byte_str : List(U8), U64 -> Str
byte_str = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => RocText.text_of([b])
        Err(_) => ""
    }

## What an input asks for: "pass", "dont", "roll", or a click turned into
## one of those.
action_of : Str -> Str
action_of = |ev|
    if ev == "pass" or ev == "PASS" or ev == "p" {
        "pass"
    } else if ev == "dont" or ev == "DONT" or ev == "d" or ev == "don't" {
        "dont"
    } else if ev == "roll" or ev == "ROLL" or ev == "r" or ev == "x" or ev == "enter" or ev == "space" {
        "roll"
    } else if ev == "stake" or ev == "s" {
        "stake"
    } else {
        match RocJson.decode(ev) {
            Ok(doc) => click_action(doc)
            Err(_) => ""
        }
    }

## A primary click on row 1: [pass] (columns 0-5), [don't] (7-13) or
## [roll] (15-20). Only the click-classified primary `release` counts.
click_action : RocJson -> Str
click_action = |doc| {
    is_release = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release"
    is_click = is_release and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
    x = RocJson.get_number_u64_or(doc, "x", 255)
    y = RocJson.get_number_u64_or(doc, "y", 255)
    if !is_click or y != 1 {
        ""
    } else if x <= 5 {
        "pass"
    } else if x >= 7 and x <= 13 {
        "dont"
    } else if x >= 15 and x <= 20 {
        "roll"
    } else if x >= 22 and x <= 28 {
        "stake"
    } else if x >= 30 and x <= 35 {
        "next"
    } else {
        ""
    }
}

## A decimal digit at `index`; 99 when it is not a digit.
digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(d) => if d >= 48 and d <= 57 d.to_u64() - 48 else 99
        Err(_) => 99
    }

twenty_zeros : List(U8)
twenty_zeros = Str.to_utf8("00000000000000000000")

## The `width`-digit number at `start`; 0 when any of it is not a digit.
number_at : List(U8), U64, U64 -> U64
number_at = |bytes, start, width| {
    offsets = List.map_with_index(List.drop_last(twenty_zeros, 20 - width), |_z, i| i)
    digits = List.map(offsets, |i| digit_at(bytes, start + i))
    if List.all(digits, |d| d <= 9) {
        List.fold(digits, 0, |acc, d| acc * 10 + d)
    } else {
        0
    }
}

## `n` in decimal, padded with zeros to `width` digits.

# --- expects ---------------------------------------------------------------

run : U64, List(Str) -> Model
run = |seed, inputs| List.fold(inputs, init(seed), |m, ev| update(m, 1, ev))

expect init(3).bank == 100 and init(3).bet == "" and init(3).die_a == 0
expect view(init(3)) == "no roll yet\n[pass] [don't] [roll] [stake] [next]\nbank 100 / goal 200 won 0 lost 0\nno bet, stake 10, point off\nnext=bet"

# A bet comes before a roll, and only one bet is on at a time.
expect run(3, ["roll"]) == init(3)
expect run(3, ["pass"]).bet == "pass" and run(3, ["dont"]).bet == "dont"
expect run(3, ["pass", "dont"]).bet == "pass"
expect run(3, ["bet"]) == init(3)
expect {
    rolled = run(3, ["pass", "roll"])
    rolled.die_a == 4 and rolled.die_b == 1 and rolled.rng != init(3).rng
}
expect view(run(3, ["pass", "roll"])) == "4 + 1 = 5\n[pass] [don't] [roll] [stake] [next]\nbank 100 / goal 200 won 0 lost 0\npass bet 10, point 5\nnext=roll"

# A total that is not settled on the come-out becomes the point.
expect {
    pointed = run(3, ["pass", "roll"])
    pointed.point == 5 and pointed.bet == "pass"
}

# Don't pass stands off on a come-out 12.
expect {
    push = run(21, ["dont", "roll"])
    push.note == "s" and push.bank == 100 and push.bet == "" and push.die_a + push.die_b == 12
}

# Whole games: betting pass from seed 3 doubles up; betting don't pass from
# the same seed busts.
doubled : Model
doubled = run(3, ["pass", "roll", "roll", "roll", "roll", "pass", "roll", "roll", "roll", "pass", "roll", "roll", "roll", "roll", "roll", "roll", "roll", "roll", "roll", "roll", "roll", "roll", "pass", "roll", "pass", "roll", "pass", "roll", "pass", "roll", "pass", "roll", "roll", "pass", "roll", "pass", "roll", "pass", "roll", "pass", "roll", "pass", "roll", "roll", "roll", "roll", "roll", "roll", "pass", "roll", "pass", "roll", "roll", "roll", "pass", "roll", "roll", "pass", "roll", "roll", "pass", "roll"])

bust : Model
bust = run(3, ["dont", "roll", "roll", "roll", "roll", "dont", "roll", "roll", "roll", "dont", "roll", "roll", "roll", "roll", "roll", "roll", "roll", "roll", "roll", "roll", "roll", "roll", "dont", "roll", "dont", "roll", "dont", "roll", "dont", "roll", "dont", "roll", "roll", "dont", "roll", "dont", "roll", "dont", "roll", "dont", "roll", "dont", "roll", "roll", "roll", "roll", "roll", "roll", "dont", "roll", "dont", "roll", "roll", "roll", "dont", "roll", "roll", "dont", "roll", "roll"])

expect doubled.bank == 200 and doubled.wins == 14 and doubled.losses == 4 and Str.contains(view(doubled), "result=doubled (won 10)")
expect bust.bank == 0 and bust.wins == 3 and bust.losses == 13 and Str.contains(view(bust), "result=bust (lost 10)")
expect update(doubled, 1, "pass") == doubled and update(bust, 1, "roll") == bust
expect Str.contains(records(doubled), "\"summary\":\"Doubled up to 200 chips\"")
expect Str.contains(records(bust), "\"summary\":\"Bust\"")
expect Str.contains(records(init(3)), "\"outcome\":\"in_progress\"")
expect update(bust, 1, "reset") == init(3)

# Snapshots round-trip, and states play could not leave restore a new game.
expect snapshot(run(3, ["pass", "roll"])) == "p05411000000000000-0345897896187325561800000000000000000003050" and restore("p05411000000000000-0345897896187325561800000000000000000003") == run(3, ["pass", "roll"])
expect restore(snapshot(init(3))) == init(3)
expect restore(snapshot(run(3, ["pass", "roll"]))) == run(3, ["pass", "roll"])
expect restore(snapshot(doubled)) == doubled
expect restore(snapshot(bust)) == bust
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect restore("-07411000000000000-0345897896187325561800000000000000000003") == init(0)
expect restore("p05711000000000000-0345897896187325561800000000000000000003") == init(0)
expect restore("p05411050000000000-0345897896187325561800000000000000000003") == init(0)
expect restore("p00550000000300013l0392280497640616691800000000000000000003") == init(0)

## Pointer clicks on the buttons bet and roll.
click_release = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
press_at = "{\"environment\":\"android\",\"event\":\"press\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":2,\"y\":1}"

expect update(init(3), 1, click_release("2", "1")) == run(3, ["pass"])
expect update(init(3), 1, click_release("9", "1")) == run(3, ["dont"])
expect update(run(3, ["pass"]), 1, click_release("17", "1")) == run(3, ["pass", "roll"])
expect update(init(3), 1, click_release("6", "1")) == init(3)
expect update(init(3), 1, click_release("2", "0")) == init(3)
expect update(init(3), 1, press_at) == init(3)
expect run(3, ["stake"]).stake == 20 and run(3, ["stake", "stake"]).stake == 50 and run(3, ["stake", "stake", "stake"]).stake == 10
expect run(3, ["stake", "pass", "stake"]).stake == 20
expect restore(snapshot(run(3, ["stake", "stake", "pass"]))) == run(3, ["stake", "stake", "pass"])
expect update(doubled, 1, "next") == init(4) and update(bust, 1, "next") == init(4)
expect run(21, ["stake", "dont", "roll"]).bank == 100

# Resume from a mid-game checkpoint: the rest of the game rolls the same
# dice as the game played straight through.
expect {
    checkpoint = run(3, ["pass", "roll", "roll", "roll", "roll", "pass", "roll", "roll", "roll", "pass", "roll", "roll", "roll", "roll", "roll", "roll", "roll", "roll", "roll", "roll", "roll", "roll", "pass", "roll", "pass", "roll", "pass", "roll", "pass", "roll", "pass"])
    restored = restore(snapshot(checkpoint))
    finished = List.fold(["roll", "roll", "pass", "roll", "pass", "roll", "pass", "roll", "pass", "roll", "pass", "roll", "roll", "roll", "roll", "roll", "roll", "pass", "roll", "pass", "roll", "roll", "roll", "pass", "roll", "roll", "pass", "roll", "roll", "pass", "roll"], restored, |m, ev| update(m, 1, ev))
    restored == checkpoint and finished == doubled and records(finished) == records(doubled)
}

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

# Legacy zero-seed stream: same faces and exact saved RNG state.
expect {
    rolled = run(0, ["pass", "roll"])
    rolled.die_a == 4 and rolled.die_b == 1 and rolled.rng == 16460966181113277408
}
