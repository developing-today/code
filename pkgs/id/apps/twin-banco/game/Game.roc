# Twin Banco. The cards follow the standard third-card tableau.
# A Bank win on six returns a Bank stake without profit.
import lib.RocText
import rng.Rng
import kit.Tape
import primitives.Cohort

Model : {
    seed : U64, rng : U64, chips : U64, rounds : U64,
    player : List(U64), bank : List(U64), trail : Str,
    choice : U64, pick : U64, status : Str, logbook : Str,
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
    seed: seed % 2147483646, rng: seed % 2147483646 + 1, chips: 6, rounds: 0,
    player: [], bank: [], trail: "", choice: 0, pick: 0,
    status: "Predict the higher hand.", logbook: "",
}

pips : U64 -> U64
pips = |c| if c % 13 >= 9 { 0 } else { c % 13 + 1 }

points : List(U64) -> U64
points = |cards| List.fold(cards, 0, |sum, c| (sum + pips(c)) % 10)

bank_draw : U64, Bool, U64 -> Bool
bank_draw = |total, drew, third|
    if !drew { total < 6 }
    else if total <= 2 { Bool.True }
    else if total == 3 { third != 8 }
    else if total == 4 { third >= 2 and third <= 7 }
    else if total == 5 { third >= 4 and third <= 7 }
    else { total == 6 and (third == 6 or third == 7) }

name : U64 -> Str
name = |n| text_at(["Player", "Bank", "Tie"], n)

# A tie returns either side's stake. A correct tie call returns nine
# units including the stake. All displayed gains are net changes.
multiple : U64, U64, U64 -> U64
multiple = |bet, winner, bank_pts|
    if winner == 2 { if bet == 2 { 9 } else { 1 } }
    else if bet != winner { 0 }
    else if winner == 1 and bank_pts == 6 { 1 }
    else { 2 }

deal : Model -> Model
deal = |m| {
    hand = shoe(m.rng, 6)
    c = hand.cards
    p = [(List.get(c, 0) ?? 0), (List.get(c, 2) ?? 0)]
    b = [(List.get(c, 1) ?? 0), (List.get(c, 3) ?? 0)]
    natural = points(p) >= 8 or points(b) >= 8
    draw_p = !natural and points(p) < 6
    draw_b = !natural and bank_draw(points(b), draw_p, pips((List.get(c, 4) ?? 0)))
    player = if draw_p { List.append(p, (List.get(c, 4) ?? 0)) } else { p }
    bank = if draw_b { List.append(b, (List.get(c, if draw_p { 5 } else { 4 }) ?? 0)) } else { b }
    winner = if points(player) > points(bank) { 0 } else if points(bank) > points(player) { 1 } else { 2 }
    mark = text_at(["P", "B", "T"], winner)
    stake = m.pick + 1
    paid = stake * multiple(m.choice, winner, points(bank))
    chips = m.chips - stake + paid
    gain = if paid > stake { paid - stake } else { 0 }
    delta = if paid == 0 { "-${stake.to_str()}" } else if gain == 0 { "push" } else { "+${gain.to_str()}" }
    label = if natural { "Natural " } else { "" }
    {
        ..m, player: player, bank: bank, chips: chips, rounds: m.rounds + 1, rng: hand.rng,
        pick: if chips < 2 { 0 } else { m.pick },
        status: "${label}${name(winner)} / ${name(m.choice)} ${delta}",
        trail: "${m.trail}${mark}",
        logbook: "${m.logbook}${digit(m.choice)}${digit(m.pick)}",
    }
}

select_at : Model, U64, U64 -> Model
select_at = |m, choice, pick|
    if choice > 2 or pick > 1 or pick >= m.chips or outcome(m) != "in_progress" { m }
    else { { ..m, choice: choice, pick: pick } }

# Button decks send the label verbatim ("[Player]"), the text box sends
# what was typed ("BANK", " tie "), and keys send one letter ("a"). Fold
# all of those to one canonical command so every surface drives the
# same controls; brackets, case, and spacing never make a button dead.
lower_byte : U8 -> U8
lower_byte = |b| if b >= 65 and b <= 90 { b + 32 } else { b }

cmd : Str -> Str
cmd = |ev| {
    bytes = List.map(Str.to_utf8(ev), lower_byte)
    kept = List.keep_if(bytes, |b| (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 63)
    RocText.text_of(kept)
}

hint_text : Model -> Str
hint_text = |m|
    if outcome(m) != "in_progress" { "Hint: [Next] deals a new shoe (seed+1) keeping your ${name(m.choice)} x${(m.pick + 1).to_str()} setup; [Reset] replays this seed." }
    else if m.rounds == 5 and m.chips == 5 { "Hint: last deal, need 2 net - stake 2 on a side, or Tie pays 8:1 if it lands." }
    else if m.rounds == 5 and m.chips < 5 { "Hint: last deal and too far behind for a side bet - only a Tie call (8:1) can still win the shoe." }
    else if m.rounds == 5 and m.chips == 6 { "Hint: last deal level - any winning side bet wins the shoe; a push only draws." }
    else if m.chips == 1 { "Hint: one chip left, stake is locked at 1. Bank lands a shade more often than Player; Tie is a long shot." }
    else if m.choice == 2 { "Hint: Tie pays 8:1 but lands rarely; Player/Bank push on a tie and Bank-on-6 pushes." }
    else { "Hint: Bank lands a shade more often than Player, but a Bank win on 6 pushes. Stake 2 only when the swing is worth it." }

danger_text : Model -> Str
danger_text = |m|
    if outcome(m) != "in_progress" { "" }
    else if m.chips == 1 { "DANGER: one chip left - a losing deal busts the shoe early." }
    else if m.rounds == 5 and m.chips <= 6 { "DANGER: last deal and not ahead - anything but a net win fails the goal." }
    else if m.pick == 1 and m.chips == 2 { "DANGER: staking both chips - a loss busts the shoe." }
    else if m.choice == 2 { "DANGER: Tie rarely lands; it usually forfeits the stake." }
    else { "" }

# Declared verbatim in the view, state-aware: [Stake] disappears when
# it could not change anything, and a finished shoe offers only the
# controls that still work.
buttons_text : Model -> Str
buttons_text = |m|
    if outcome(m) != "in_progress" { "Buttons: [Next] [Reset] [Hint]" }
    else if m.chips < 2 { "Buttons: [Player] [Bank] [Tie] [Deal] [Hint] [Reset]" }
    else { "Buttons: [Player] [Bank] [Tie] [Stake] [Deal] [Hint] [Reset]" }

# Next escalates to the following seed's shoe but keeps the setup the
# player finished with, so a Bank x2 player stays Bank x2.
next_shoe : Model -> Model
next_shoe = |m| {
    fresh = init(m.seed + 1)
    pick = if m.pick < fresh.chips { m.pick } else { 0 }
    { ..fresh, choice: m.choice, pick: pick, status: "New shoe: kept ${name(m.choice)} x${(pick + 1).to_str()}. Goal: >6 after 6 deals." }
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
id_raw_update = |m, _pid, ev| {
    c = cmd(ev)
    if ev == "" or c == "tick" { m }
    else if c == "reset" or c == "restart" or c == "replay" or c == "r" { init(m.seed) }
    else if c == "hint" or c == "help" or c == "h" or c == "?" { { ..m, status: hint_text(m) } }
    else if outcome(m) != "in_progress" {
        if c == "next" or c == "n" or c == "continue" or c == "again" or c == "new" { next_shoe(m) }
        else { { ..m, status: "Shoe over (${outcome(m)}). [Next] keeps your side/stake on a new shoe; [Reset] replays this seed." } }
    }
    else if c == "next" or c == "n" or c == "continue" or c == "again" or c == "new" {
        { ..m, status: "Not yet: ${(6 - m.rounds).to_str()} deal(s) left in this shoe. [Deal] to play on." }
    }
    else if c == "a" or c == "player" or c == "p" or c == "left" { select_at(m, 0, m.pick) }
    else if c == "d" or c == "bank" or c == "banker" or c == "b" or c == "right" { select_at(m, 1, m.pick) }
    else if c == "w" or c == "tie" or c == "t" or c == "up" { select_at(m, 2, m.pick) }
    else if c == "stake" or c == "s" or c == "down" or c == "bet" {
        if m.chips < 2 { { ..m, status: "Stake locked at 1: only ${m.chips.to_str()} chip left. [Deal] to play it." } }
        else { select_at(m, m.choice, 1 - m.pick) }
    }
    else if c == "1" { select_at(m, m.choice, 0) }
    else if c == "2" {
        if m.chips < 2 { { ..m, status: "Cannot stake 2 with ${m.chips.to_str()} chip. Stake stays 1." } }
        else { select_at(m, m.choice, 1) }
    }
    else if c == "x" or c == "deal" or c == "enter" or c == "space" or c == "go" or ev == " " { deal(m) }
    else { { ..m, status: "Unknown command. Use ${buttons_text(m)} or type player/bank/tie/stake/deal/hint." } }
}

show : List(U64) -> Str
show = |cards| if List.is_empty(cards) { "-\n?? ??" } else { "${points(cards).to_str()}\n${faces(cards)}" }

view : Model -> Str
view = |m| {
    head = "TWIN BANCO  ${m.rounds.to_str()}/6  Play chips ${m.chips.to_str()}"
    table = "Player ${show(m.player)}\nBank ${show(m.bank)}\nTrail ${m.trail}"
    stake = m.pick + 1
    result = outcome(m)
    info = if result == "in_progress" { "Bet ${name(m.choice)} x${stake.to_str()}  Bank 6 pushes" } else { "${result}! [Next] new shoe keeping ${name(m.choice)} x${stake.to_str()}  [Reset] replay" }
    need = if m.chips > 6 { "ahead by ${(m.chips - 6).to_str()}" } else if m.chips == 6 { "level, need 1 more to win" } else { "need ${(7 - m.chips).to_str()} more to win" }
    last = if result == "in_progress" and m.rounds == 5 { " - LAST DEAL" } else { "" }
    goal = if result == "in_progress" { "Goal: finish 6 deals with >6 chips (${need})${last}" } else { "Goal was >6 after 6 deals: ${result} with ${m.chips.to_str()} chips" }
    danger = danger_text(m)
    danger_line = if danger == "" { "" } else { "${danger}\n" }
    "${head}\n${table}\n${m.status}\n${info}\n${goal}\n${danger_line}${hint_text(m)}\n${buttons_text(m)}\nKeys: A/D/W pick  S stake  X/Enter deal  H hint  R reset; words work too"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

outcome : Model -> Str
outcome = |m|
    if m.rounds < 6 and m.chips >= 1 { "in_progress" }
    else if m.chips > 6 { "won" }
    else if m.chips == 6 { "draw" }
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
    "{\"chips\":${chips},\"rounds\":${rounds},\"app_result\":{\"app_id\":\"twin-banco\",\"result_kind\":\"completion\",\"players\":[\"guest\"],\"outcome\":\"${result}\",\"score\":${chips},\"summary\":\"${chips} fictional chips, ${result}\"}}"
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
    "B1${seed.to_str()}${digit(m.choice)}${digit(m.pick)}${m.logbook}"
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
    if n < 15 or n > 27 or n % 2 != 1 {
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

expect points([0, 9, 12]) == 1 and points([7, 4]) == 3
expect !bank_draw(3, Bool.True, 8) and bank_draw(3, Bool.True, 9)
expect bank_draw(6, Bool.True, 7) and !bank_draw(6, Bool.False, 7)
expect multiple(1, 1, 6) == 1 and multiple(2, 2, 7) == 9 and multiple(0, 2, 7) == 1
expect play(init(0), "dsx").chips == 8 and play(init(0), "sxs").chips == 4
expect play(init(0), "x").player == [14, 36, 0] and play(init(0), "x").bank == [39, 18]

finish = play(init(0), "dxaxdxaxdxax")
expect finish.rounds == 6 and finish.chips == 12 and outcome(finish) == "won"
expect Str.contains(records(finish), "\"score\":12")
expect update(finish, 0, "tick") == finish and play(finish, "axdz").chips == finish.chips and play(finish, "axdz").rounds == 6 and Str.contains(play(finish, "axdz").status, "[Next]")
expect update(finish, 1, "reset") == init(0)
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}xx") == init(0)
expect restore("bad") == init(0) and restore("ZZ1000000000000") == init(0)
expect {
    pending = play(init(2147483645), "wxw")
    restore(snapshot(pending)) == pending and update(pending, 1, "reset") == init(2147483645)
}
expect update(init(1), 1, "tick") == init(1) and update(init(0), 1, "?").chips == 6 and Str.contains(update(init(0), 1, "?").status, "Hint:")

expect finish.trail == "BPBPBP"
expect update(finish, 1, "next").seed == 1 and update(finish, 1, "next").chips == 6 and update(finish, 1, "next").rounds == 0 and Str.contains(update(init(0), 1, "next").status, "Not yet")
expect update(init(0), 1, "bank") == update(init(0), 1, "d")
expect update(init(0), 1, "deal") == update(init(0), 1, "x")
expect Str.contains(view(init(0)), "[Deal]") and Str.contains(view(finish), "[Next]")

# Every declared button label drives the same command verbatim,
# capitalized, or typed as a word; aliases land on the same controls.
expect update(update(init(0), 1, "d"), 1, "[Player]") == update(init(0), 1, "a") and update(init(0), 1, "BANK") == update(init(0), 1, "d") and update(init(0), 1, " Tie ") == update(init(0), 1, "w")
expect update(init(0), 1, "[Stake]").pick == 1 and update(init(0), 1, "[Deal]") == update(init(0), 1, "x") and update(finish, 1, "[Next]").seed == 1 and update(init(0), 1, "[Reset]") == init(0)
expect update(init(0), 1, "banker").choice == 1 and update(init(0), 1, "2").pick == 1 and update(update(init(0), 1, "s"), 1, "1").pick == 0 and update(init(0), 1, "go").rounds == 1

# Invalid input answers back without touching chips, rounds, or the
# snapshot; a premature next and a locked stake explain themselves.
expect {
    bad = update(init(0), 1, "frobnicate")
    Str.contains(bad.status, "Unknown command") and bad.chips == 6 and bad.rounds == 0 and snapshot(bad) == snapshot(init(0))
}
expect {
    low = play(init(0), "axdxaxdxax")
    low.chips == 1 and low.rounds == 5 and Str.contains(update(low, 1, "[Stake]").status, "Stake locked") and Str.contains(view(low), "DANGER") and Str.contains(view(low), "Buttons: [Player] [Bank] [Tie] [Deal] [Hint] [Reset]")
}

# Goal, hint, and the state-aware Buttons row are declared in the view.
expect Str.contains(view(init(0)), "Goal: finish 6 deals with >6 chips") and Str.contains(view(init(0)), "Hint:") and Str.contains(view(init(0)), "Buttons: [Player] [Bank] [Tie] [Stake] [Deal] [Hint] [Reset]")
expect Str.contains(view(finish), "Buttons: [Next] [Reset] [Hint]") and Str.contains(update(init(0), 1, "[Hint]").status, "Hint:")

# Lose and draw are playable to completion, not just the win route:
# backing the wrong side every deal empties the stack on deal six,
# staking two into the same trap busts early, and three wins against
# three losses lands exactly level.
lose = play(init(0), "axdxaxdxaxdx")
expect lose.rounds == 6 and lose.chips == 0 and outcome(lose) == "lost" and lose.trail == "BPBPBP"
bust = play(init(0), "asxdxax")
expect bust.rounds == 3 and bust.chips == 0 and outcome(bust) == "lost"
expect outcome(play(init(0), "dxaxdxdxaxdx")) == "draw" and play(init(0), "dxaxdxdxaxdx").chips == 6

# Next escalates to seed+1 while preserving the finished setup.
expect {
    before = play(init(0), "dxaxdxaxdxdsx")
    kept = update(before, 1, "[Next]")
    before.chips == 9 and outcome(before) == "won" and kept.seed == 1 and kept.chips == 6 and kept.rounds == 0 and kept.choice == 1 and kept.pick == 1 and Str.contains(kept.status, "kept Bank x2")
}

# Legacy B1 snapshot bytes are unchanged and still restore.
expect snapshot(finish) == "B11000000000000100010001000" and restore("B11000000000000100010001000") == finish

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
