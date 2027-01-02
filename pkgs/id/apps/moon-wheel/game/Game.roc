# Single-zero wheel. Choices 0..5 cover halves, 6 covers dozens,
# 7 is a straight, 8 a vertical split and 9 a three-number street.
# Z stakes 1-3 chips (capped by the stack): press a hot hand or
# protect a lead across the six spins instead of forced 1-chip bets.
# The view declares bracket button rows whose tokens are exactly the
# commands update accepts, so buttons, the text box and a terminal
# all send the same words; plain aliases (spin, stake, left, bet
# names, stake1..3, help) work too. Rejected input sets a notice
# instead of failing silently. Finishing a run unlocks `next`: a
# rematch on a fresh wheel sequence with the goal raised by one
# chip per level (level 1: finish above 6, level 2: above 7, ...).
# `reset` replays the same seed at the same level.
import lib.RocText
import rng.Rng
import kit.Tape
import primitives.Cohort

Model : {
    difficulty : Str,
    seed : U64, rng : U64, chips : U64, rounds : U64,
    choice : U64, pick : U64, stake : U64, pocket : U64, trail : Str,
    status : Str, logbook : Str, level : U64, notice : Str,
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

is_one_of : Str, List(Str) -> Bool
is_one_of = |ev, words| List.any(words, |w| w == ev)

# Notices are a finite catalogue so a notice can ride in the
# snapshot as one digit (see snapshot/restore) and a restored
# model is exactly the model that was saved.
notice_text : U64 -> Str
notice_text = |code| text_at([
    "",
    "Unknown command - [help] lists commands; nothing was spent.",
    "Run over - [next] rematch or [reset] replay; nothing changed.",
    "This bet has no numbers to pick - [a]/[d] changes bet type.",
    "Stake capped by your stack - the wager shown is what a miss costs.",
    "Commands: [a]/[d] bet, [w]/[s] pick, [z] stake, [x] spin, bet names select, [next] after a run, [reset] replay.",
    "Finish this run first - [next] unlocks when it ends.",
], code)

notice_code : Str -> U64
notice_code = |notice|
    if notice == notice_text(1) { 1 }
    else if notice == notice_text(2) { 2 }
    else if notice == notice_text(3) { 3 }
    else if notice == notice_text(4) { 4 }
    else if notice == notice_text(5) { 5 }
    else if notice == notice_text(6) { 6 }
    else { 0 }

clamp_level : U64 -> U64
clamp_level = |level| if level < 1 { 1 } else if level > 9 { 9 } else { level }

# Chips needed to win: finish strictly above this. Level 1 keeps
# the original goal (above 6, draw at 6); each rematch raises it.
threshold : Model -> U64
threshold = |m| 5 + clamp_level(m.level)

init_level : U64, U64 -> Model
init_level = |seed, level| {
    lvl = clamp_level(level)
    goal = 5 + lvl
    {
        difficulty: "normal",
        seed: seed % 2147483646, rng: seed % 2147483646 + 1, chips: 6, rounds: 0,
        choice: 0, pick: 0, stake: 1, pocket: 37, trail: "",
        status: if lvl == 1 {
            "Six spins. Stake 1-3 chips with Z."
        } else {
            "Level ${lvl.to_str()} rematch. Six spins, finish above ${goal.to_str()} chips."
        },
        logbook: "", level: lvl, notice: "",
    }
}

init : U64 -> Model
init = |seed| init_level(seed, 1)

red : U64 -> Bool
red = |n| List.any([1, 3, 5, 7, 9, 12, 14, 16, 18, 19, 21, 23, 25, 27, 30, 32, 34, 36], |p| p == n)

colour : U64 -> Str
colour = |n| if n == 0 { "Green" } else if red(n) { "Red" } else { "Black" }

options : U64 -> U64
options = |c| if c == 6 { 3 } else if c == 7 { 37 } else if c == 8 { 33 } else if c == 9 { 12 } else { 1 }

profit : U64 -> U64
profit = |c| if c == 6 { 2 } else if c == 7 { 35 } else if c == 8 { 17 } else if c == 9 { 11 } else { 1 }

covers : U64, U64, U64 -> Bool
covers = |c, p, n|
    if c == 7 { n == p }
    else if n == 0 { Bool.False }
    else if c == 0 { red(n) }
    else if c == 1 { !red(n) }
    else if c == 2 { n % 2 == 1 }
    else if c == 3 { n % 2 == 0 }
    else if c == 4 { n <= 18 }
    else if c == 5 { n >= 19 }
    else if c == 6 { (n - 1) / 12 == p }
    else if c == 8 { n == p + 1 or n == p + 4 }
    else { (n - 1) / 3 == p }

bet : U64, U64 -> Str
bet = |c, p| {
    width = if c == 6 { 12 } else if c == 9 { 3 } else { 1 }
    lo = p * width + 1
    hi = if c == 8 { lo + 3 } else { lo + width - 1 }
    if c == 6 { "Dozen ${lo.to_str()}-${hi.to_str()}" }
    else if c == 7 { "Straight ${p.to_str()}" }
    else if c == 8 { "Split ${lo.to_str()}/${hi.to_str()}" }
    else if c == 9 { "Street ${lo.to_str()}-${hi.to_str()}" }
    else { text_at(["Red", "Black", "Odd", "Even", "Low 1-18", "High 19-36"], c) }
}

wager : Model -> U64
wager = |m| if m.stake < m.chips { m.stake } else { m.chips }

spin : Model -> Model
spin = |m| {
    draw = Rng.park_miller_sample(m.rng, 37)
    n = draw.index
    hit = covers(m.choice, m.pick, n)
    stake = wager(m)
    gain = profit(m.choice) * stake
    change = if hit { "+${gain.to_str()}" } else { "-${stake.to_str()}" }
    {
        ..m,
        rng: draw.rng, pocket: n, rounds: m.rounds + 1, notice: "",
        chips: if hit { m.chips + gain } else { m.chips - stake },
        status: "Last bet ${bet(m.choice, m.pick)} for ${stake.to_str()}  ${change}",
        trail: "${m.trail} ${n.to_str()}",
        logbook: "${m.logbook}${digit(m.choice + 10 * (stake - 1))}${digit(m.pick)}",
    }
}

select_full : Model, U64, U64, U64 -> Model
select_full = |m, choice, pick, stake|
    if choice > 9 or pick >= options(choice) or stake < 1 or stake > 3 or outcome(m) != "in_progress" { m }
    else { { ..m, choice: choice, pick: pick, stake: stake, notice: "" } }

# Changing bet type keeps the pick where the new bet has room for
# it (clamped by wrapping) instead of silently resetting to 0.
select_bet : Model, U64 -> Model
select_bet = |m, choice| select_full(m, choice, m.pick % options(choice), m.stake)

set_stake : Model, U64 -> Model
set_stake = |m, stake|
    { ..m, stake: stake, notice: if stake > m.chips { notice_text(4) } else { "" } }

# A rematch moves to a fresh wheel sequence; the offset is never a
# multiple of the seed modulus, so the sequence always changes.
next_seed : Model -> U64
next_seed = |m| (m.seed + 7919 + clamp_level(m.level) * 104729) % 2147483646

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(id_diff_parts) =>
            if id_diff_parts.before == "difficulty" or id_diff_parts.before == "DIFFICULTY" or id_diff_parts.before == "Difficulty" {
                match Cohort.parse_difficulty(id_diff_parts.after) {
                    Ok(id_diff_d) => if id_diff_d == "easy" or id_diff_d == "normal" or id_diff_d == "hard" { Ok(id_diff_d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    match id_parse_diff_cmd(ev) {
        Ok(id_diff_d) => { ..m, difficulty: id_diff_d, notice: "Difficulty: ${id_diff_d}" }
        Err(_) => {
            id_diff_next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and id_diff_next.difficulty == "normal" {
                { ..id_diff_next, difficulty: m.difficulty }
            } else {
                id_diff_next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, ev| {
    span = options(m.choice)
    if ev == "tick" { m }
    else if is_one_of(ev, ["reset", "restart", "replay"]) { init_level(m.seed, m.level) }
    else if is_one_of(ev, ["help", "?", "commands"]) { { ..m, notice: notice_text(5) } }
    else if outcome(m) != "in_progress" {
        if is_one_of(ev, ["next", "rematch", "again", "continue", "level"]) {
            init_level(next_seed(m), clamp_level(m.level) + 1)
        } else { { ..m, notice: notice_text(2) } }
    }
    else if is_one_of(ev, ["next", "rematch", "again", "continue", "level"]) { { ..m, notice: notice_text(6) } }
    else if is_one_of(ev, ["a", "A", "left", "prev", "previous", "bet-", "<"]) { select_bet(m, (m.choice + 9) % 10) }
    else if is_one_of(ev, ["d", "D", "right", "bet+", "bet", ">"]) { select_bet(m, (m.choice + 1) % 10) }
    else if is_one_of(ev, ["w", "W", "up", "pick+", "pick", "number+", "+"]) {
        if span == 1 { { ..m, notice: notice_text(3) } } else { select_full(m, m.choice, (m.pick + 1) % span, m.stake) }
    }
    else if is_one_of(ev, ["s", "S", "down", "pick-", "number-", "-"]) {
        if span == 1 { { ..m, notice: notice_text(3) } } else { select_full(m, m.choice, (m.pick + span - 1) % span, m.stake) }
    }
    else if is_one_of(ev, ["z", "Z", "stake", "chip", "chips", "raise"]) { set_stake(m, m.stake % 3 + 1) }
    else if ev == "stake1" { set_stake(m, 1) }
    else if ev == "stake2" { set_stake(m, 2) }
    else if ev == "stake3" { set_stake(m, 3) }
    else if is_one_of(ev, ["red", "Red"]) { select_bet(m, 0) }
    else if is_one_of(ev, ["black", "Black"]) { select_bet(m, 1) }
    else if is_one_of(ev, ["odd", "Odd"]) { select_bet(m, 2) }
    else if is_one_of(ev, ["even", "Even"]) { select_bet(m, 3) }
    else if is_one_of(ev, ["low", "Low"]) { select_bet(m, 4) }
    else if is_one_of(ev, ["high", "High"]) { select_bet(m, 5) }
    else if is_one_of(ev, ["dozen", "Dozen"]) { select_bet(m, 6) }
    else if is_one_of(ev, ["straight", "Straight"]) { select_bet(m, 7) }
    else if is_one_of(ev, ["split", "Split"]) { select_bet(m, 8) }
    else if is_one_of(ev, ["street", "Street"]) { select_bet(m, 9) }
    else if is_one_of(ev, ["x", "X", "spin", "roll", "go", "play"]) { spin(m) }
    else { { ..m, notice: notice_text(1) } }
}

hint : Model -> Str
hint = |m| {
    goal = threshold(m)
    stake = wager(m)
    gain = profit(m.choice) * stake
    result = outcome(m)
    next_level = clamp_level(clamp_level(m.level) + 1)
    next_goal = 5 + next_level
    after_miss = m.chips - stake
    ahead = if m.chips > goal { m.chips - goal } else { 0 }
    need = if m.chips <= goal { goal - m.chips + 1 } else { 0 }
    spins_left = if m.rounds <= 6 { 6 - m.rounds } else { 0 }
    if result == "won" {
        "WON with ${m.chips.to_str()} chips - [next] level ${next_level.to_str()} rematch (goal above ${next_goal.to_str()}) or [reset] replay."
    } else if result == "draw" {
        "DRAW at ${m.chips.to_str()} chips - the goal was above ${goal.to_str()}. [next] rematch or [reset] replay."
    } else if result == "lost" {
        "LOST with ${m.chips.to_str()} chips - the goal was above ${goal.to_str()}. [next] rematch or [reset] replay."
    } else if m.rounds == 5 {
        if after_miss > goal {
            "Final spin: even a miss keeps you above the goal."
        } else if m.chips > goal {
            "Final spin: a miss drops you to ${after_miss.to_str()} - lower the stake ([stake1]) to protect the lead."
        } else if m.chips + gain > goal {
            "Final spin: this bet can reach the goal; a miss ends below it."
        } else {
            "DANGER: this bet cannot reach above ${goal.to_str()} even on a hit - raise the stake or pick longer odds with [d]."
        }
    } else if stake >= m.chips {
        "DANGER: all-in - a miss busts the run with spins to spare."
    } else if m.chips > goal {
        "Ahead of the goal by ${ahead.to_str()} - protect it with small stakes or press with [z]."
    } else {
        "Need +${need.to_str()} net in ${spins_left.to_str()} spins to finish above ${goal.to_str()}."
    }
}

view : Model -> Str
view = |m| {
    goal = threshold(m)
    head = "MOON WHEEL  Level ${clamp_level(m.level).to_str()}  ${m.rounds.to_str()}/6  Play chips ${m.chips.to_str()}  Goal above ${goal.to_str()}"
    latest = if m.pocket == 37 { "Ready" } else { "${m.pocket.to_str()} ${colour(m.pocket)}" }
    covered = 36 / (profit(m.choice) + 1)
    zero_note = if m.choice < 6 { "  Green zero beats this bet." } else { "" }
    table = "Pocket ${latest}\n${bet(m.choice, m.pick)}  Stake ${wager(m).to_str()} chip(s)  Pays ${profit(m.choice).to_str()} to 1  Covers ${covered.to_str()} of 37 pockets${zero_note}\nTrack${m.trail}"
    notice_line = if m.notice == "" { "" } else { "Notice: ${m.notice}\n" }
    buttons = if outcome(m) != "in_progress" {
        "[next] Rematch  [reset] Replay  [help] Help"
    } else {
        "[a] Bet-  [d] Bet+  [w] Pick+  [s] Pick-  [z] Stake  [x] Spin  [help] Help\n[red] [black] [odd] [even] [low] [high] [dozen] [straight] [split] [street]  [stake1] [stake2] [stake3]"
    }
    "${head}\n${table}\n${m.status}\n${notice_line}${hint(m)}\n${buttons}\nGoal: finish six spins above ${goal.to_str()} chips (draw at ${goal.to_str()}); busting ends the run early."
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

outcome : Model -> Str
outcome = |m|
    if m.rounds < 6 and m.chips >= 1 { "in_progress" }
    else if m.chips > threshold(m) { "won" }
    else if m.chips == threshold(m) { "draw" }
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
    level = clamp_level(m.level).to_str()
    "{\"chips\":${chips},\"rounds\":${rounds},\"level\":${level},\"pocket\":${m.pocket.to_str()},\"app_result\":{\"app_id\":\"moon-wheel\",\"result_kind\":\"completion\",\"players\":[\"guest\"],\"outcome\":\"${result}\",\"score\":${chips},\"summary\":\"level ${level}, ${chips} fictional chips, ${result}\"}}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |acc, b| update(acc, 1, b))

seed_value : List(U8) -> U64
seed_value = |bytes| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 2, len: 11 }))) {
    Ok(n) => if n >= 10000000000 { n - 10000000000 } else { 0 }
    Err(_) => 0
}

# Save the current selectors plus two digits per committed action;
# the choice digit also carries the stake (choice + 10 * (stake - 1)).
# Free cursor motion never extends this log. Rebuild chips by replay.
# Additive suffix: a level-1 run with no notice snapshots exactly as
# the legacy format did. Any other state appends "!LN" (level digit,
# notice-code digit); "!" never occurs in the legacy core, so legacy
# strings still restore, and non-canonical suffixes are rejected by
# the snapshot(candidate) == s check below.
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
    core = "M1${seed.to_str()}${digit(m.choice + 10 * (m.stake - 1))}${digit(m.pick)}${m.logbook}"
    code = notice_code(m.notice)
    if clamp_level(m.level) == 1 and code == 0 { core }
    else { "${core}!${digit(clamp_level(m.level))}${digit(code)}" }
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
    suffix_byte = if n >= 3 {
        match List.get(bytes, n - 3) {
            Ok(b) => b
            Err(_) => 0
        }
    } else { 0 }
    has_suffix = n >= 18 and suffix_byte == 33
    core_len = if has_suffix { n - 3 } else { n }
    level = if has_suffix { number(bytes, n - 2) } else { 1 }
    code = if has_suffix { number(bytes, n - 1) } else { 0 }
    if core_len < 15 or core_len > 27 or core_len % 2 != 1 or level < 1 or level > 9 or code > 6 {
        init(0)
    } else {
        ids = List.map_with_index(List.repeat("", (core_len - 15) / 2), |_v, i| i)
        head_code = number(bytes, 13)
        requested = head_code / 10 + 1
        replay = List.fold(ids, init_level(seed_value(bytes), level), |m, i| {
            code_digit = number(bytes, 15 + i * 2)
            # The log stores the paid stake. On a capped last spin keep the
            # selector too, since a finished wheel rejects selector changes.
            paid = code_digit / 10 + 1
            stake = if i + 1 == List.len(ids) and paid == m.chips and requested > paid and requested <= 3 { requested } else { paid }
            chosen = select_full(m, code_digit % 10, number(bytes, 16 + i * 2), stake)
            update(chosen, 1, "x")
        })
        selected = select_full(replay, head_code % 10, number(bytes, 14), head_code / 10 + 1)
        candidate = { ..selected, notice: notice_text(code) }
        if snapshot(candidate) == s { candidate } else { init(0) }
    }
}

expect !covers(1, 0, 0) and !covers(3, 0, 0) and covers(7, 0, 0)
expect covers(8, 32, 36) and covers(8, 32, 33) and !covers(8, 32, 34)
expect covers(9, 11, 34) and !covers(9, 10, 34) and covers(6, 2, 25)
expect {
    pockets = List.map_with_index(List.repeat("", 37), |_v, i| i)
    kinds = List.map_with_index(List.repeat("", 10), |_v, i| i)
    List.all(kinds, |c| {
        hits = List.keep_if(pockets, |n| covers(c, options(c) - 1, n))
        List.len(hits) * (profit(c) + 1) == 36
    })
}
expect play(init(0), "aaas").pick == 36 and play(init(0), "x").chips == 5
expect play(init(0), "zx").chips == 4 and play(init(0), "zzx").chips == 3 and play(init(0), "zzzx").chips == 5
expect spin({ ..init(0), chips: 2, stake: 3 }).chips == 0
expect restore(snapshot(play(init(0), "zz"))) == play(init(0), "zz")
expect restore(snapshot(play(init(0), "zzxdx"))) == play(init(0), "zzxdx")

finish = play(init(0), "dxxxaxxax")
expect finish.rounds == 6 and finish.chips == 22 and outcome(finish) == "won"
expect Str.contains(records(finish), "\"score\":22")
# Changed intentionally: commands after a finished run now set a
# notice instead of failing silently; tick stays a silent no-op.
expect update(finish, 0, "tick") == finish and play(finish, "axdz").chips == 22 and play(finish, "axdz").notice != ""
expect update(finish, 1, "reset") == init(0)
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}xx") == init(0)
# Legacy snapshot string (pre-level format) still restores exactly.
expect restore("M11000000000090101010000090") == finish
expect restore("bad") == init(0) and restore("ZZ1000000000000") == init(0)
expect {
    pending = play(init(2147483645), "axdaw")
    restore(snapshot(pending)) == pending and update(pending, 1, "reset") == init(2147483645)
}
# Changed intentionally: "?" is now the help command and sets a
# notice; unknown words do too, without spending anything. Tick
# remains silent.
expect update(init(1), 1, "tick") == init(1) and update(init(0), 1, "?").notice != ""
expect {
    rejected = update(init(0), 1, "bogus")
    rejected.notice != "" and rejected.chips == 6 and rejected.rounds == 0
        and restore(snapshot(rejected)) == rejected
}
expect finish.pocket == 1 and finish.trail == " 22 26 17 14 12 1"

# Aliases and declared button tokens reach the same actions.
expect update(init(0), 1, "spin") == update(init(0), 1, "x")
expect update(init(0), 1, "X") == update(init(0), 1, "x")
expect update(init(0), 1, "stake") == update(init(0), 1, "z")
expect update(init(0), 1, "left") == update(init(0), 1, "a")
expect update(init(0), 1, "right") == update(init(0), 1, "d")
expect update(init(0), 1, "black").choice == 1 and update(init(0), 1, "straight").choice == 7
expect update(init(0), 1, "stake3").stake == 3 and update(init(0), 1, "help").notice != ""
expect Str.contains(view(init(0)), "[x] Spin") and Str.contains(view(finish), "[next] Rematch")
# W/S on a bet with no pick is explained, not silent, and the
# notice survives a snapshot round-trip.
expect {
    nopick = update(init(0), 1, "w")
    nopick.pick == 0 and nopick.notice != "" and restore(snapshot(nopick)) == nopick
}
# Changing bet type preserves the pick where it fits.
expect play(init(0), "aaas").choice == 7 and update(play(init(0), "aaas"), 1, "d").pick == 3
expect update(update(init(0), 1, "street"), 1, "w").pick == 1

# Lose path to completion: red at stake 3 busts on the second
# black pocket; draw path: black at stake 1 nets zero.
bust = play(init(0), "zzxx")
expect bust.chips == 0 and bust.rounds == 2 and outcome(bust) == "lost"
drawn = play(init(0), "dxxxxxx")
expect drawn.chips == 6 and drawn.rounds == 6 and outcome(drawn) == "draw"
expect restore(snapshot(bust)) == bust and restore(snapshot(drawn)) == drawn

# Next/rematch: only after a run ends, fresh sequence, goal up by
# one chip per level, reset keeps the level.
expect update(init(0), 1, "next").notice != "" and update(init(0), 1, "next").rounds == 0
rematch = update(finish, 1, "next")
expect rematch.level == 2 and rematch.rounds == 0 and rematch.chips == 6 and rematch.seed != finish.seed
expect outcome(rematch) == "in_progress" and threshold(rematch) == 7
expect restore(snapshot(rematch)) == rematch and update(rematch, 1, "reset") == rematch
expect update(play(rematch, "x"), 1, "reset").level == 2
expect update(bust, 1, "rematch").level == 2 and update(drawn, 1, "again").level == 2
# The raised goal bites: 7 chips wins level 1 but only draws level 2.
expect outcome({ ..finish, chips: 7 }) == "won" and outcome({ ..finish, chips: 7, level: 2 }) == "draw"
expect outcome({ ..finish, chips: 8, level: 2 }) == "won"
# A level-2 run played to completion snapshots and restores, and
# its own next step escalates again.
expect {
    level2_done = play(rematch, "xxxxxx")
    level2_done.rounds == 6 or level2_done.chips == 0
}
expect {
    level2_done = play(rematch, "xxxxxx")
    restore(snapshot(level2_done)) == level2_done
        and update(level2_done, 1, "next").level == 3
}

expect snapshot(restore("M111328458826J8009071H2G198!12")) == "M111328458826J8009071H2G198!12"

# Oracle (R4.16): selectable difficulty updates emitted Cohort fields in records().
expect {
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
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
