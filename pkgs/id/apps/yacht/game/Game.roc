import lib.RocJson
import rng.Rng
import dice.Scorecard
import lib.RocText
import primitives.Cohort

# A one-player game of Yacht, the dice game Yahtzee grew out of.
#
# Each turn the player rolls five dice up to three times, holding any dice
# between rolls, then scores the dice in one of thirteen categories. Every
# category is used once, so the game lasts thirteen turns. The dice come
# from a xorshift generator seeded by the host, so a game replays the same
# rolls from the same seed and every peer sees the same dice.
#
# Inputs: "roll"; a die number "1"-"5" to hold or release it after a roll;
# a category name ("ones" .. "sixes", "three kind", "four kind",
# "full house", "small straight", "large straight", "yacht", "chance") to
# score the dice there; clicks on the dice, the roll line or a category;
# "hint" (advice, three per game), "help", "next" once the game is over,
# and "reset". Input is case-insensitive, bracketed button labels such as
# "[Roll]" work verbatim, and unknown or extra words are refused with a
# visible notice that uses no roll or turn. An upper section of 63 or more
# earns a 35-point bonus. Each level has a target score (150, rising by 25
# to a cap of 250): beat it and "next" banks the score and raises the
# target; miss it and "next" retries the level. "reset" replays the same
# seed keeping level, bank and hints already spent.

Model : {
    seed : U64,
    rng : U64,
    dice : List(U64),
    held : List(Bool),
    rolls : U64,
    scores : List(U64),
    level : U64,
    bank : U64,
    hints : U64,
    notice : U64,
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

## A category not scored yet.
unused : U64
unused = 255

categories : List(Str)
categories = [
    "ones",
    "twos",
    "threes",
    "fours",
    "fives",
    "sixes",
    "three_kind",
    "four_kind",
    "full_house",
    "small_straight",
    "large_straight",
    "yacht",
    "chance",
]

labels : List(Str)
labels = [
    "ones           ",
    "twos           ",
    "threes         ",
    "fours          ",
    "fives          ",
    "sixes          ",
    "three kind     ",
    "four kind      ",
    "full house     ",
    "small straight ",
    "large straight ",
    "yacht          ",
    "chance         ",
]

## Button labels for the categories; each works verbatim as input.
display_names : List(Str)
display_names = [
    "Ones",
    "Twos",
    "Threes",
    "Fours",
    "Fives",
    "Sixes",
    "Three Kind",
    "Four Kind",
    "Full House",
    "Small Straight",
    "Large Straight",
    "Yacht",
    "Chance",
]

no_dice : List(U64)
no_dice = [0, 0, 0, 0, 0]

none_held : List(Bool)
none_held = [Bool.False, Bool.False, Bool.False, Bool.False, Bool.False]

init : U64 -> Model
init = |seed| fresh(seed, 1, 0, 0)

## A new game at `seed` keeping the given setup: level, banked score and
## hints already spent. Reset and next both go through here, so neither
## drops the setup.
fresh : U64, U64, U64, U64 -> Model
fresh = |seed, level, bank, hints| {
    rng = Rng.initialize(seed)
    { difficulty: "normal", seed: seed, rng: rng, dice: no_dice, held: none_held, rolls: 0, scores: [unused, unused, unused, unused, unused, unused, unused, unused, unused, unused, unused, unused, unused], level: level, bank: bank, hints: hints, notice: 0 }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => m
        }
    } else {
        { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    if trimmed == "" {
        model
    } else if Str.starts_with(trimmed, "{") {
        # Pointer events are JSON; a press or a click off the board is not
        # a refused word, so it stays silent.
        dispatch(model, click_action(trimmed), Bool.True)
    } else {
        dispatch(model, action_of(canonical(trimmed)), Bool.False)
    }
}

## Notice codes: 0 none, 1 unknown input, 2 hint, 3 help, 4 not available
## now, 5 hints exhausted. A refused input only sets the notice: it never
## uses a roll or a turn. A successful move clears the notice, so hint
## advice cannot silently track new dice for free.
dispatch : Model, U64, Bool -> Model
dispatch = |model, action, from_click|
    if action == 200 {
        fresh(model.seed, model.level, model.bank, model.hints)
    } else if action == 202 {
        notice = if model.notice == 3 0 else 3
        { ..model, notice: notice }
    } else if action == 203 {
        next_game(model)
    } else if action == 201 {
        hint_game(model)
    } else if action == 100 {
        if over(model) or model.rolls >= 3 { ..model, notice: 4 } else roll(model)
    } else if action >= 1 and action <= 5 {
        if model.rolls < 1 or model.rolls > 2 { ..model, notice: 4 } else toggle(model, action - 1)
    } else if action >= 10 and action <= 22 {
        if model.rolls < 1 or score_at(model.scores, action - 10) != unused { ..model, notice: 4 } else score_in(model, action - 10)
    } else if from_click {
        model
    } else {
        { ..model, notice: 1 }
    }

## After the last category: a win banks the score and raises the level
## (and so the target); a loss retries the level with the bank untouched.
## Either way the new game continues the generator, so its dice differ,
## and the hint allowance refills.
next_game : Model -> Model
next_game = |model|
    if !over(model) {
        { ..model, notice: 4 }
    } else if won(model) {
        level = if model.level >= 20 20 else model.level + 1
        fresh(model.rng, level, model.bank + total(model.scores), 0)
    } else {
        fresh(model.rng, model.level, model.bank, 0)
    }

## Advice is capped at three hints per game.
hint_game : Model -> Model
hint_game = |model|
    if over(model) {
        { ..model, notice: 4 }
    } else if model.hints >= 3 {
        { ..model, notice: 5 }
    } else {
        { ..model, hints: model.hints + 1, notice: 2 }
    }

## Roll every die that is not held; the first roll of a turn rolls all
## five. Three rolls is the most a turn allows.
roll : Model -> Model
roll = |model|
    if model.rolls >= 3 {
        model
    } else {
        first_roll = model.rolls == 0
        result = List.fold(
            [0, 1, 2, 3, 4],
            { rng: model.rng, dice: [] },
            |acc, i| {
                if first_roll or !held_at(model.held, i) {
                    next = Rng.roll_six(acc.rng)
                    { rng: next.state, dice: List.concat(acc.dice, [next.face]) }
                } else {
                    { rng: acc.rng, dice: List.concat(acc.dice, [die_at(model.dice, i)]) }
                }
            },
        )
        # Holding only matters between rolls, so the third roll lets go of the
        # dice. A save with dice held after it would not load.
        held = if first_roll or model.rolls == 2 none_held else model.held
        { ..model, rng: result.rng, dice: result.dice, held: held, rolls: model.rolls + 1, notice: 0 }
    }

## Hold or release a die. Only between rolls: after the first roll and
## before the third.
toggle : Model, U64 -> Model
toggle = |model, i|
    if model.rolls < 1 or model.rolls > 2 {
        model
    } else {
        held = match List.set(model.held, i, !held_at(model.held, i)) {
            Ok(updated) => updated
            Err(_) => model.held
        }
        { ..model, held: held, notice: 0 }
    }

## Score the dice in category `k` if the turn has rolled and the category
## is free, then start the next turn.
score_in : Model, U64 -> Model
score_in = |model, k|
    if model.rolls < 1 or score_at(model.scores, k) != unused {
        model
    } else {
        scores = match List.set(model.scores, k, score_of(k, model.dice)) {
            Ok(updated) => updated
            Err(_) => model.scores
        }
        { ..model, dice: no_dice, held: none_held, rolls: 0, scores: scores, notice: 0 }
    }

## The dice, one per four columns and held dice in brackets; the roll line;
## a line per category; the totals; the goal and danger lines; any notice;
## then the Buttons row(s) for exactly what works in this state. The first
## fifteen rows keep their places, so pointer clicks still land as before.
view : Model -> Str
view = |model| {
    dice = List.fold(
        [0, 1, 2, 3, 4],
        "",
        |acc, i| {
            value = die_at(model.dice, i)
            cell = if value == 0 {
                " -  "
            } else if held_at(model.held, i) {
                "[${value.to_str()}] "
            } else {
                " ${value.to_str()}  "
            }
            "${acc}${cell}"
        },
    )
    # Preview what each open category would pay right now, starring the
    # best, so the choice is a decision instead of arithmetic homework.
    previews = preview_rows(model)
    best = List.fold(previews, 0, |prev, choice| if choice.gain > prev choice.gain else prev)
    rows = List.fold(
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
        "",
        |acc, k| {
            value = score_at(model.scores, k)
            shown = if value != unused {
                value.to_str()
            } else if model.rolls == 0 {
                "-"
            } else {
                match List.find_first(previews, |choice| choice.k == k) {
                    Err(_) => "-"
                    Ok(choice) => {
                        gain = choice.gain
                        star = if gain == best and best > 0 " *" else ""
                        extra = if choice.bonus_added > 0 " bonus +${choice.bonus_added.to_str()}" else ""
                        "- (+${gain.to_str()})${star}${extra} -> ${choice.result.to_str()}"
                    }
                }
            }
            "${acc}${label_at(k)} ${shown}\n"
        },
    )
    upper = upper_total(model.scores)
    totals = "upper ${upper.to_str()}/63 bonus ${bonus(model.scores).to_str()} total ${total(model.scores).to_str()}"
    next = if over(model) {
        "over"
    } else if model.rolls == 0 {
        "roll"
    } else if model.rolls == 3 {
        "choose"
    } else {
        "roll or choose"
    }
    notice_block = if model.notice == 0 "" else "${notice_line(model)}\n"
    "${dice}\nroll ${model.rolls.to_str()}/3\n${rows}${totals}\nnext=${next}\n${goal_line(model)}\n${danger_line(model)}\n${notice_block}${buttons_line(model)}"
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
    final = total(model.scores)
    outcome = if over(model) "finished" else "in_progress"
    result = if !over(model) "in_progress" else if won(model) "win" else "lose"
    summary = if over(model) {
        "Yacht finished with ${final.to_str()} points"
    } else {
        "Yacht in progress (${used(model.scores).to_str()} of 13 categories, ${final.to_str()} points)"
    }
    encode_or_crash(
        RocJson.Object([
            { key: "dice", value: RocJson.Array(List.map(model.dice, |d| RocJson.Number(d.to_str()))) },
            { key: "rolls", value: RocJson.Number(model.rolls.to_str()) },
            {
                key: "scores",
                value: RocJson.Object(
                    List.map(
                        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
                        |k| {
                            value = score_at(model.scores, k)
                            json = if value == unused RocJson.Null else RocJson.Number(value.to_str())
                            { key: name_at(k), value: json }
                        },
                    ),
                ),
            },
            { key: "total", value: RocJson.Number(final.to_str()) },
            { key: "level", value: RocJson.Number(model.level.to_str()) },
            { key: "target", value: RocJson.Number(target_of(model.level).to_str()) },
            { key: "bank", value: RocJson.Number(model.bank.to_str()) },
            { key: "hints", value: RocJson.Number(model.hints.to_str()) },
            { key: "grade", value: RocJson.String(grade_of(model)) },
            { key: "result", value: RocJson.String(result) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("yacht") },
                    { key: "result_kind", value: RocJson.String("score") },
                    { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                    { key: "score", value: RocJson.Number(final.to_str()) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "summary", value: RocJson.String(summary) },
                ]),
            },
        ]),
    )
}

## A snapshot is fixed width: the rolls (1 digit), the five dice (0 before
## the first roll), the five holds (0 or 1), the thirteen scores (three
## digits each, 255 for unused), then the generator state and the seed as
## twenty digits each, then the setup: level (2 digits), bank (6), hints
## spent (1) and notice code (1). The older ninety-digit form without the
## setup suffix still restores, at level 1 with an empty bank.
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
    dice = List.fold(model.dice, "", |acc, d| "${acc}${d.to_str()}")
    held = List.fold(model.held, "", |acc, h| if h "${acc}1" else "${acc}0")
    scores = List.fold(model.scores, "", |acc, s| "${acc}${RocText.zero_pad(s, 3)}")
    "${model.rolls.to_str()}${dice}${held}${scores}${RocText.zero_pad(model.rng, 20)}${RocText.zero_pad(model.seed, 20)}${RocText.zero_pad(model.level, 2)}${RocText.zero_pad(model.bank, 6)}${model.hints.to_str()}${model.notice.to_str()}"
}

## A snapshot is only taken back if play could leave it: dice showing
## only after a roll, holds only between rolls, every score no higher than
## its category allows, no turn in progress once all thirteen are used,
## and a setup within its caps. Anything else restores a new game.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    rolls = digit_at(bytes, 0)
    dice = List.map([1, 2, 3, 4, 5], |i| digit_at(bytes, i))
    held_digits = List.map([6, 7, 8, 9, 10], |i| digit_at(bytes, i))
    scores = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], |k| number_at(bytes, 11 + 3 * k, 3))
    rng = number_at(bytes, 50, 20)
    seed = number_at(bytes, 70, 20)
    extended = List.len(bytes) == 100
    level = if extended number_at(bytes, 90, 2) else 1
    bank = if extended number_at(bytes, 92, 6) else 0
    hints = if extended digit_at(bytes, 98) else 0
    notice = if extended digit_at(bytes, 99) else 0
    shape_ok = (List.len(bytes) == 90 or extended) and rolls <= 3 and List.all(held_digits, |h| h <= 1)
    suffix_ok = !extended or List.all([90, 91, 92, 93, 94, 95, 96, 97, 98, 99], |i| digit_at(bytes, i) <= 9)
    dice_ok = if rolls == 0 {
        List.all(dice, |d| d == 0) and List.all(held_digits, |h| h == 0)
    } else {
        List.all(dice, |d| d >= 1 and d <= 6)
    }
    holds_ok = rolls == 1 or rolls == 2 or List.all(held_digits, |h| h == 0)
    scores_ok = List.all([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], |k| {
        value = score_at(scores, k)
        value == unused or value <= max_score(k)
    })
    finished = List.all(scores, |s| s != unused)
    setup_ok = suffix_ok and level >= 1 and level <= 20 and hints <= 3 and notice <= 5 and !(finished and notice == 2)
    if !shape_ok or !dice_ok or !holds_ok or !scores_ok or !setup_ok or rng == 0 or (finished and rolls != 0) {
        init(0)
    } else {
        { difficulty: "normal", seed: seed, rng: rng, dice: dice, held: List.map(held_digits, |h| h == 1), rolls: rolls, scores: scores, level: level, bank: bank, hints: hints, notice: notice }
    }
}

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "yacht attempted to encode an invalid or oversized JSON value"
}

## A non-negative integer field; 255 when absent or not a U64.

die_at : List(U64), U64 -> U64
die_at = |dice, i|
    match List.get(dice, i) {
        Ok(d) => d
        Err(_) => 0
    }

held_at : List(Bool), U64 -> Bool
held_at = |held, i|
    match List.get(held, i) {
        Ok(h) => h
        Err(_) => Bool.False
    }

score_at : List(U64), U64 -> U64
score_at = |scores, k|
    match List.get(scores, k) {
        Ok(s) => s
        Err(_) => unused
    }

name_at : U64 -> Str
name_at = |k|
    match List.get(categories, k) {
        Ok(name) => name
        Err(_) => ""
    }

label_at : U64 -> Str
label_at = |k|
    match List.get(labels, k) {
        Ok(label) => label
        Err(_) => ""
    }

over : Model -> Bool
over = |model| List.all(model.scores, |s| s != unused)

used : List(U64) -> U64
used = |scores| List.len(List.keep_if(scores, |s| s != unused))

upper_total : List(U64) -> U64
upper_total = |scores| List.fold([0, 1, 2, 3, 4, 5], 0, |acc, k| {
    s = score_at(scores, k)
    if s == unused acc else acc + s
})

bonus : List(U64) -> U64
bonus = |scores| if upper_total(scores) >= 63 35 else 0

total : List(U64) -> U64
total = |scores| List.fold(scores, bonus(scores), |acc, s| if s == unused acc else acc + s)

## The score to beat at `level`: 150, rising 25 a level to a 250 cap.
target_of : U64 -> U64
target_of = |level|
    if level <= 1 {
        150
    } else if level >= 5 {
        250
    } else {
        150 + 25 * (level - 1)
    }

won : Model -> Bool
won = |model| over(model) and total(model.scores) >= target_of(model.level)

## Compared by adding to the total, so no subtraction can underflow.
grade_of : Model -> Str
grade_of = |model| {
    final = total(model.scores)
    target = target_of(model.level)
    if !over(model) {
        "in progress"
    } else if final >= target + 50 {
        "S"
    } else if final >= target {
        "A"
    } else if final + 25 >= target {
        "B"
    } else if final + 50 >= target {
        "C"
    } else {
        "D"
    }
}

## The best final total still reachable: every open category at its
## maximum, plus the upper bonus if it is unearned but still reachable.
max_possible : Model -> U64
max_possible = |model| {
    open_max = List.fold([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], 0, |acc, k| if score_at(model.scores, k) == unused acc + max_score(k) else acc)
    open_upper = List.fold([0, 1, 2, 3, 4, 5], 0, |acc, k| if score_at(model.scores, k) == unused acc + max_score(k) else acc)
    bonus_extra = if bonus(model.scores) == 0 and upper_total(model.scores) + open_upper >= 63 35 else 0
    total(model.scores) + open_max + bonus_extra
}

## Points still needed for the target, and the pace per open category.
need_of : Model -> U64
need_of = |model| {
    final = total(model.scores)
    target = target_of(model.level)
    if final >= target 0 else target - final
}

pace_of : Model -> U64
pace_of = |model| {
    left = 13 - used(model.scores)
    if left == 0 0 else (need_of(model) + left - 1) / left
}

goal_line : Model -> Str
goal_line = |model| {
    final = total(model.scores)
    target = target_of(model.level)
    if over(model) {
        verdict = if won(model) "WIN" else "LOSE"
        "GOAL: Level ${model.level.to_str()} target ${target.to_str()} - ${verdict} with ${final.to_str()} (grade ${grade_of(model)}), bank ${model.bank.to_str()}"
    } else {
        left = 13 - used(model.scores)
        "GOAL: Level ${model.level.to_str()} target ${target.to_str()} - total ${final.to_str()}, need ${need_of(model).to_str()} in ${left.to_str()} categories (pace ${pace_of(model).to_str()}/category), bank ${model.bank.to_str()}"
    }
}

danger_line : Model -> Str
danger_line = |model| {
    final = total(model.scores)
    target = target_of(model.level)
    ceiling = max_possible(model)
    if over(model) and won(model) {
        "DANGER: none - target beaten by ${(final - target).to_str()}; [Next] banks ${final.to_str()} and raises the target"
    } else if over(model) {
        "DANGER: target missed by ${(target - final).to_str()}; [Next] retries level ${model.level.to_str()}, [Reset] replays this seed"
    } else if ceiling < target {
        "DANGER: target out of reach (max possible ${ceiling.to_str()} < ${target.to_str()}) - play for the grade"
    } else if model.rolls == 3 {
        "DANGER: no rerolls left - must score now; slack ${(ceiling - target).to_str()} (max possible ${ceiling.to_str()})"
    } else if bonus(model.scores) == 0 and upper_total(model.scores) + List.fold([0, 1, 2, 3, 4, 5], 0, |acc, k| if score_at(model.scores, k) == unused acc + max_score(k) else acc) < 63 {
        "DANGER: upper bonus out of reach (upper ${upper_total(model.scores).to_str()}/63); slack ${(ceiling - target).to_str()} (max possible ${ceiling.to_str()})"
    } else {
        "DANGER: slack ${(ceiling - target).to_str()} (max possible ${ceiling.to_str()}), ${(3 - model.rolls).to_str()} rolls left this turn"
    }
}

## The open category paying most for the current dice. Ties go to the
## later category, so an all-zero choice still names an open one.
best_category : Model -> { k : U64, pts : U64 }
best_category = |model|
    List.fold(
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
        { k: 12, pts: 0 },
        |prev, k| {
            gain = score_of(k, model.dice)
            if score_at(model.scores, k) == unused and gain >= prev.pts { k: k, pts: gain } else prev
        },
    )

## The face showing most often, lowest on a tie.
mode_face : List(U64) -> { face : U64, count : U64 }
mode_face = |dice|
    List.fold(
        [1, 2, 3, 4, 5, 6],
        { face: 1, count: 0 },
        |prev, face| {
            count = face_count(dice, face)
            if count > prev.count { face: face, count: count } else prev
        },
    )

display_at : U64 -> Str
display_at = |k|
    match List.get(display_names, k) {
        Ok(name) => name
        Err(_) => ""
    }

notice_line : Model -> Str
notice_line = |model|
    if model.notice == 1 {
        "Notice: unknown input - no roll or turn used. Press [Help] for commands."
    } else if model.notice == 2 {
        hint_line(model)
    } else if model.notice == 3 {
        "Help: [Roll] rolls the unheld dice (3 rolls a turn); [Hold 1] to [Hold 5] toggle holds between rolls; a category button scores there and ends the turn. [Hint] gives advice, 3 per game. [Next] appears when the game ends: a win banks the score and raises the target, a loss retries the level. [Reset] replays this seed keeping level, bank and spent hints. Typing works too, any case: roll, hold 2, three kind, score yacht."
    } else if model.notice == 4 {
        "Notice: not available now - no roll or turn used. Check the Buttons row."
    } else if model.notice == 5 {
        "Notice: hints exhausted (3/3) - no roll or turn used."
    } else {
        ""
    }

hint_line : Model -> Str
hint_line = |model| {
    used_hints = "Hint (${model.hints.to_str()}/3 used):"
    best = best_category(model)
    mode = mode_face(model.dice)
    if model.rolls == 0 {
        "${used_hints} roll first; pace is ${pace_of(model).to_str()}/category for target ${target_of(model.level).to_str()}, and 63 in the upper six earns +35."
    } else if model.rolls == 3 {
        "${used_hints} score ${display_at(best.k)} for ${best.pts.to_str()} now - no rerolls left."
    } else if mode.count >= 2 {
        "${used_hints} hold the ${mode.count.to_str()} dice showing ${mode.face.to_str()} and reroll the rest; best now is ${display_at(best.k)} (+${best.pts.to_str()})."
    } else {
        "${used_hints} no pair showing - reroll freely or chase a straight; best now is ${display_at(best.k)} (+${best.pts.to_str()})."
    }
}

## Only buttons that work in this state are declared: no Roll once the
## rolls are spent, no holds before a roll or after the third, category
## buttons only for open categories once dice are showing, Next only
## once the game is over.
buttons_line : Model -> Str
buttons_line = |model| {
    main = if over(model) {
        "Buttons: [Next] [Reset] [Help]"
    } else if model.rolls == 0 {
        "Buttons: [Roll] [Hint] [Reset] [Help]"
    } else if model.rolls == 3 {
        "Buttons: [Hint] [Reset] [Help]"
    } else {
        "Buttons: [Roll] [Hold 1] [Hold 2] [Hold 3] [Hold 4] [Hold 5] [Hint] [Reset] [Help]"
    }
    cats = List.fold(
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
        "",
        |acc, k| if score_at(model.scores, k) == unused "${acc} [${display_at(k)}]" else acc,
    )
    if model.rolls >= 1 and !over(model) and cats != "" {
        "${main}\nButtons:${cats}"
    } else {
        main
    }
}

## How many dice show `face`.
face_count : List(U64), U64 -> U64
face_count = |dice, face| List.len(List.keep_if(dice, |d| d == face))

## The points the dice score in category `k`.
score_of : U64, List(U64) -> U64
score_of = |k, hand| Scorecard.score(category_at(k), hand) ?? 0

category_at : U64 -> Scorecard.Category
category_at = |k| match k {
    0 => Scorecard.Category.Ones
    1 => Scorecard.Category.Twos
    2 => Scorecard.Category.Threes
    3 => Scorecard.Category.Fours
    4 => Scorecard.Category.Fives
    5 => Scorecard.Category.Sixes
    6 => Scorecard.Category.ThreeKind
    7 => Scorecard.Category.FourKind
    8 => Scorecard.Category.FullHouse
    9 => Scorecard.Category.SmallStraight
    10 => Scorecard.Category.LargeStraight
    11 => Scorecard.Category.FiveAlike
    _ => Scorecard.Category.Chance
}

# Adapt the historical ordered score slots without changing snapshot format.
shared_card : List(U64) -> Scorecard.State
shared_card = |scores| {
    filled = List.keep_if([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], |k| score_at(scores, k) != unused)
    { used: List.map(filled, |k| { category: category_at(k), points: score_at(scores, k) }) }
}

preview_rows : Model -> List({ k : U64, gain : U64, result : U64, bonus_added : U64 })
preview_rows = |model| {
    if model.rolls == 0 {
        []
    } else {
        open = List.keep_if([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], |k| score_at(model.scores, k) == unused)
        choices = Scorecard.preview_totals(shared_card(model.scores), model.dice) ?? []
        List.map_with_index(choices, |choice, index| {
            k: List.get(open, index) ?? 13,
            gain: choice.slot.points,
            result: choice.resulting.total,
            bonus_added: choice.bonus_added,
        })
    }
}

## The most category `k` can score, for checking restored snapshots.
max_score : U64 -> U64
max_score = |k|
    if k <= 5 {
        5 * (k + 1)
    } else if k == 8 {
        25
    } else if k == 9 {
        30
    } else if k == 10 {
        40
    } else if k == 11 {
        50
    } else {
        30
    }

## Canonical form of a typed input, settled before anything is recorded:
## one pair of button brackets comes off, case folds, underscores, hyphens
## and tabs become spaces, runs of spaces collapse, and a trailing "!"
## drops. Aliases then match exactly, so extra words never slip through.
canonical : Str -> Str
canonical = |ev| {
    bytes = Str.to_utf8(RocText.trim(ev))
    last_index = if List.len(bytes) >= 2 List.len(bytes) - 1 else 0
    bracketed = List.len(bytes) >= 2 and byte_at(bytes, 0) == 91 and byte_at(bytes, last_index) == 93
    inner = if bracketed {
        List.drop_last(List.drop_first(bytes, 1), 1)
    } else {
        bytes
    }
    mapped = List.map(inner, |b| {
        if b >= 65 and b <= 90 {
            b + 32
        } else if b == 95 or b == 45 or b == 9 or b == 33 {
            32
        } else {
            b
        }
    })
    collapsed = List.fold(mapped, [], |acc, b| {
        last = if List.is_empty(acc) 32 else byte_at(acc, List.len(acc) - 1)
        if b == 32 and last == 32 {
            acc
        } else {
            List.concat(acc, [b])
        }
    })
    last_byte = if List.is_empty(collapsed) 0 else byte_at(collapsed, List.len(collapsed) - 1)
    trimmed_bytes = if last_byte == 32 {
        List.drop_last(collapsed, 1)
    } else {
        collapsed
    }
    match Str.from_utf8(trimmed_bytes) {
        Ok(text) => text
        Err(_) => ""
    }
}

byte_at : List(U8), U64 -> U64
byte_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => b.to_u64()
        Err(_) => 0
    }

## What a canonical input asks for: 100 is a roll, 1-5 toggles that die,
## 10-22 scores category 0-12, 200 reset, 201 hint, 202 help, 203 next,
## and 0 is "not a move". Matching is exact: "roll please", "hold 1 2"
## and "score ones extra" are all refused, and "score" only ever takes a
## category, never another verb.
action_of : Str -> U64
action_of = |ev|
    if ev == "roll" or ev == "r" or ev == "reroll" {
        100
    } else if ev == "reset" or ev == "restart" or ev == "new game" {
        200
    } else if ev == "hint" or ev == "tip" or ev == "advice" {
        201
    } else if ev == "help" or ev == "?" or ev == "commands" or ev == "how" {
        202
    } else if ev == "next" or ev == "continue" or ev == "next level" {
        203
    } else if Str.starts_with(ev, "hold ") {
        hold_number(Str.drop_prefix(ev, "hold "))
    } else if Str.starts_with(ev, "toggle ") {
        hold_number(Str.drop_prefix(ev, "toggle "))
    } else if Str.starts_with(ev, "score ") {
        category_action(Str.drop_prefix(ev, "score "))
    } else if ev == "1" or ev == "2" or ev == "3" or ev == "4" or ev == "5" {
        hold_number(ev)
    } else {
        category_action(ev)
    }

hold_number : Str -> U64
hold_number = |ev|
    if ev == "1" or ev == "one" {
        1
    } else if ev == "2" or ev == "two" {
        2
    } else if ev == "3" or ev == "three" {
        3
    } else if ev == "4" or ev == "four" {
        4
    } else if ev == "5" or ev == "five" {
        5
    } else {
        0
    }

category_action : Str -> U64
category_action = |ev|
    if ev == "ones" or ev == "1s" {
        10
    } else if ev == "twos" or ev == "2s" {
        11
    } else if ev == "threes" or ev == "3s" {
        12
    } else if ev == "fours" or ev == "4s" {
        13
    } else if ev == "fives" or ev == "5s" {
        14
    } else if ev == "sixes" or ev == "6s" {
        15
    } else if ev == "three kind" or ev == "3 kind" or ev == "three of a kind" {
        16
    } else if ev == "four kind" or ev == "4 kind" or ev == "four of a kind" {
        17
    } else if ev == "full house" or ev == "fullhouse" {
        18
    } else if ev == "small straight" {
        19
    } else if ev == "large straight" {
        20
    } else if ev == "yacht" or ev == "yahtzee" {
        21
    } else if ev == "chance" {
        22
    } else {
        0
    }

## A primary click: on die i of row 0 (four columns per die) toggles it,
## anywhere on the roll line (row 1) rolls, and on category row 2 + k scores
## category k. Only the click-classified primary `release` counts.
click_action : Str -> U64
click_action = |ev| match RocJson.decode(ev) {
    Ok(doc) => {
        is_release = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release"
        is_click = is_release and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
        x = RocJson.get_number_u64_or(doc, "x", 255)
        y = RocJson.get_number_u64_or(doc, "y", 255)
        if !is_click {
            0
        } else if y == 0 and x <= 19 {
            x / 4 + 1
        } else if y == 1 {
            100
        } else if y >= 2 and y <= 14 {
            10 + y - 2
        } else {
            0
        }
    }
    Err(_) => 0
}

## A decimal digit at `index`; 99 when it is not a digit.
digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(d) => if d >= 48 and d <= 57 d.to_u64() - 48 else 99
        Err(_) => 99
    }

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

twenty_zeros : List(U8)
twenty_zeros = Str.to_utf8("00000000000000000000")

## `n` in decimal, padded with zeros to `width` digits.

# --- expects ---------------------------------------------------------------

run : U64, List(Str) -> Model
run = |seed, inputs| List.fold(inputs, init(seed), |m, ev| update(m, 1, ev))

expect init(7).rolls == 0 and init(7).dice == no_dice and List.all(init(7).scores, |s| s == unused)

# Same game score slots, actual category and upper-bonus preview. A zero
# remains a valid open choice; preview never files a slot or advances a turn.
expect {
    m = { ..init(7), dice: [6, 6, 6, 1, 1], rolls: 1, scores: [3, 6, 9, 12, 15, unused, unused, unused, unused, unused, unused, unused, 0] }
    previews = preview_rows(m)
    match List.find_first(previews, |row| row.k == 5) {
        Ok(row) => row.gain == 18 and row.bonus_added == 35 and row.result == 98
            and Str.contains(view(m), "(+18) bonus +35 -> 98")
            and total(score_in(m, 5).scores) == row.result
            and !List.any(previews, |preview| preview.k == 12)
            and score_at(m.scores, 5) == unused
            and snapshot(restore(snapshot(m))) == snapshot(m)
        Err(_) => Bool.False
    }
}

# Scoring each category from fixed dice.
expect score_of(0, [1, 1, 3, 1, 6]) == 3 and score_of(5, [6, 6, 2, 6, 6]) == 24
expect score_of(6, [2, 2, 2, 5, 6]) == 17 and score_of(7, [2, 2, 2, 5, 6]) == 0
expect score_of(7, [4, 4, 1, 4, 4]) == 17
expect score_of(8, [2, 2, 3, 3, 3]) == 25 and score_of(8, [3, 3, 3, 3, 3]) == 0 and score_of(8, [2, 2, 3, 3, 4]) == 0
expect score_of(9, [1, 3, 4, 2, 6]) == 30 and score_of(9, [1, 2, 3, 5, 6]) == 0
expect score_of(10, [2, 3, 4, 5, 6]) == 40 and score_of(10, [1, 2, 3, 4, 6]) == 0
expect score_of(11, [6, 6, 6, 6, 6]) == 50 and score_of(11, [6, 6, 6, 6, 5]) == 0
expect score_of(12, [6, 6, 6, 6, 5]) == 29

# The third roll keeps the held dice but lets go of them, so the turn can be
# saved and loaded at any point.
expect {
    third = run(7, ["roll", "1", "3", "roll", "roll"])
    third.rolls == 3 and List.all(third.held, |h| !h) and restore(snapshot(third)) == third
}

# Rolls come from the seed, held dice stay put, and a turn has three rolls.
expect run(7, ["roll"]).dice== [4, 1, 4, 2, 5]
expect {
    held = run(7, ["roll", "1", "3", "roll"])
    held.dice == [4, 2, 4, 2, 1] and held.held == [Bool.True, Bool.False, Bool.True, Bool.False, Bool.False] and held.rolls == 2
}
# A fourth roll is refused with a notice; dice and rolls are untouched.
expect {
    spent = run(7, ["roll", "roll", "roll", "roll"])
    spent.dice == run(7, ["roll", "roll", "roll"]).dice and spent.rolls == 3 and Str.contains(view(spent), "Notice: not available now")
}
expect run(7, ["roll", "roll", "roll"]).dice == [2, 5, 1, 4, 1]
expect run(7, ["roll"]) != run(8, ["roll"])

# Holds only count between rolls, and scoring needs a roll and a free
# category. Refusals show a notice and use nothing.
expect run(7, ["1"]).rolls == 0 and Str.contains(view(run(7, ["1"])), "Notice: not available now")
expect {
    late_hold = run(7, ["roll", "roll", "roll", "1"])
    late_hold.dice == run(7, ["roll", "roll", "roll"]).dice and late_hold.rolls == 3 and Str.contains(view(late_hold), "Notice: not available now")
}
expect run(7, ["chance"]).rolls == 0 and List.all(run(7, ["chance"]).scores, |s| s == unused) and Str.contains(view(run(7, ["chance"])), "Notice: not available now")
expect {
    once = run(7, ["roll", "chance"])
    run(7, ["roll", "chance", "roll", "chance"]).scores == run(7, ["roll", "chance", "roll"]).scores and once.rolls == 0 and once.dice == no_dice
}
expect {
    refused = run(7, ["roll", "sevens"])
    refused.dice == run(7, ["roll"]).dice and refused.rolls == 1 and Str.contains(view(refused), "Notice: unknown input")
}
expect run(7, ["roll", "6"]).rolls == 1 and Str.contains(view(run(7, ["roll", "6"])), "Notice: unknown input")
# Malformed pointer JSON is not a word: silent, and nothing moves.
expect run(7, ["roll", "{not json"]) == run(7, ["roll"])

# A whole game: roll once each turn and fill the categories in order.
whole : Model
whole = run(42, ["roll", "ones", "roll", "twos", "roll", "threes", "roll", "fours", "roll", "fives", "roll", "sixes", "roll", "three_kind", "roll", "four_kind", "roll", "full_house", "roll", "small_straight", "roll", "large_straight", "roll", "yacht", "roll", "chance"])

expect whole.scores == [2, 4, 0, 4, 10, 0, 0, 0, 0, 30, 0, 0, 16] and total(whole.scores) == 66 and over(whole)
expect update(whole, 1, "roll").scores == whole.scores and Str.contains(view(update(whole, 1, "roll")), "Notice: not available now")
expect Str.contains(records(whole), "\"summary\":\"Yacht finished with 66 points\"")
expect Str.contains(records(whole), "\"result_kind\":\"score\"")
expect Str.contains(records(whole), "\"score\":66")
expect Str.contains(view(whole), "\nupper 20/63 bonus 0 total 66\nnext=over")
expect update(whole, 1, "reset") == init(42)
expect run(42, ["roll", "roll", "roll", "ones", "roll", "roll", "roll", "twos", "roll", "roll", "roll", "threes", "roll", "roll", "roll", "fours", "roll", "roll", "roll", "fives", "roll", "roll", "roll", "sixes", "roll", "roll", "roll", "three_kind", "roll", "roll", "roll", "four_kind", "roll", "roll", "roll", "full_house", "roll", "roll", "roll", "small_straight", "roll", "roll", "roll", "large_straight", "roll", "roll", "roll", "yacht", "roll", "roll", "roll", "chance"]).scores == [1, 0, 0, 4, 10, 12, 17, 0, 25, 0, 0, 0, 16]

expect Str.contains(view(run(7, ["roll", "1", "3"])), "[4]  1  [4]  2   5  \nroll 1/3\n") and Str.contains(view(run(7, ["roll"])), "chance          - (+16) *")

# The upper bonus: 63 or more in the upper section adds 35.
expect {
    upper = restore("000000000000030060090120150182552552552552552552550000000000000000004200000000000000000042")
    upper.scores == [3, 6, 9, 12, 15, 18, 255, 255, 255, 255, 255, 255, 255] and total(upper.scores) == 98 and bonus(upper.scores) == 35
}

# Snapshots round-trip, and states play could not leave restore a new game.
expect restore(snapshot(init(7))) == init(7)
expect restore(snapshot(run(7, ["roll", "1", "3"]))) == run(7, ["roll", "1", "3"])
expect restore(snapshot(whole)) == whole
expect snapshot(run(7, ["roll", "1", "3"])) == "1414251010025525525525525525525525525525525525525508474076621961470850000000000000000000070100000000"
# The legacy ninety-digit snapshot (no setup suffix) still restores.
expect restore("141425101002552552552552552552552552552552552552550847407662196147085000000000000000000007") == run(7, ["roll", "1", "3"])
# A tampered setup suffix (hints past the cap) restores a new game.
expect restore("1414251010025525525525525525525525525525525525525508474076621961470850000000000000000000070100000090") == init(0)
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect restore("141725101002552552552552552552552552552552552552550847407662196147085000000000000000000007") == init(0)
expect restore("041425101002552552552552552552552552552552552552550847407662196147085000000000000000000007") == init(0)
expect restore("141425101000262552552552552552552552552552552552550847407662196147085000000000000000000007") == init(0)

## Pointer clicks: a die toggles its hold, the roll line rolls, and a
## category row scores it.
click_release = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
press_at = "{\"environment\":\"android\",\"event\":\"press\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":0,\"y\":1}"

expect update(init(7), 1, click_release("3", "1")) == run(7, ["roll"])
expect update(run(7, ["roll"]), 1, click_release("9", "0")) == run(7, ["roll", "3"])
expect update(run(7, ["roll"]), 1, click_release("0", "14")) == run(7, ["roll", "chance"])
expect update(init(7), 1, press_at) == init(7)
expect update(run(7, ["roll"]), 1, click_release("0", "15")) == run(7, ["roll"])

# Resume from a mid-game checkpoint: the rest of the game rolls the same
# dice as the game played straight through.
expect {
    checkpoint = run(42, ["roll", "ones", "roll", "twos", "roll", "threes", "roll", "fours", "roll", "fives", "roll", "sixes"])
    restored = restore(snapshot(checkpoint))
    finished = List.fold(["roll", "three_kind", "roll", "four_kind", "roll", "full_house", "roll", "small_straight", "roll", "large_straight", "roll", "yacht", "roll", "chance"], restored, |m, ev| update(m, 1, ev))
    restored == checkpoint and finished == whole and records(finished) == records(whole)
}

# Lane RA: word aliases, spaced category names, preview star.
expect run(7, ["r"]) == run(7, ["roll"])
expect run(7, ["roll", "hold 2"]) == run(7, ["roll", "2"])
expect run(7, ["roll", "score full house"]) == run(7, ["roll", "full_house"])
expect restore(snapshot(run(7, ["roll", "hold 1"]))) == run(7, ["roll", "1"])

# Lane XC: declared Buttons rows are state-appropriate and every label
# works verbatim as input.
expect Str.contains(view(init(7)), "Buttons: [Roll] [Hint] [Reset] [Help]")
expect Str.contains(view(run(7, ["roll"])), "Buttons: [Roll] [Hold 1] [Hold 2] [Hold 3] [Hold 4] [Hold 5] [Hint] [Reset] [Help]")
expect Str.contains(view(run(7, ["roll"])), "Buttons: [Ones] [Twos] [Threes] [Fours] [Fives] [Sixes] [Three Kind] [Four Kind] [Full House] [Small Straight] [Large Straight] [Yacht] [Chance]")
expect {
    spent = run(7, ["roll", "roll", "roll"])
    Str.contains(view(spent), "Buttons: [Hint] [Reset] [Help]") and !Str.contains(view(spent), "[Roll]") and !Str.contains(view(spent), "[Hold 1]")
}
expect Str.contains(view(whole), "Buttons: [Next] [Reset] [Help]") and !Str.contains(view(whole), "[Hint]")
expect run(7, ["[Roll]"]) == run(7, ["roll"])
expect run(7, ["roll", "[Hold 2]"]) == run(7, ["roll", "2"])
expect run(7, ["roll", "[Chance]"]) == run(7, ["roll", "chance"])
expect run(7, ["roll", "[Three Kind]"]) == run(7, ["roll", "three_kind"])
expect Str.contains(view(run(7, ["[Help]"])), "Help: [Roll] rolls")
expect run(7, ["[Help]", "[Help]"]) == init(7)

# Case, spacing, underscores, hyphens and aliases canonicalise to the
# same move; extra words are refused with a notice and use nothing.
expect run(7, ["  ROLL  "]) == run(7, ["roll"])
expect run(7, ["roll", "HOLD   Two"]) == run(7, ["roll", "2"])
expect run(7, ["roll", "score THREE-KIND"]) == run(7, ["roll", "three_kind"])
expect run(7, ["roll", "Yahtzee"]) == run(7, ["roll", "yacht"])
expect {
    extra = run(7, ["roll", "roll please"])
    extra.dice == run(7, ["roll"]).dice and extra.rolls == 1 and Str.contains(view(extra), "Notice: unknown input")
}
expect {
    extra_hold = run(7, ["roll", "hold 1 2"])
    List.all(extra_hold.held, |h| !h) and extra_hold.rolls == 1 and Str.contains(view(extra_hold), "Notice: unknown input")
}
expect {
    extra_score = run(7, ["roll", "score ones extra"])
    List.all(extra_score.scores, |s| s == unused) and extra_score.rolls == 1 and Str.contains(view(extra_score), "Notice: unknown input")
}
expect Str.contains(view(run(7, ["score roll"])), "Notice: unknown input")

# GOAL and DANGER come from the real state; hints are capped at three.
expect Str.contains(view(init(7)), "GOAL: Level 1 target 150 - total 0, need 150 in 13 categories (pace 12/category), bank 0")
expect Str.contains(view(init(7)), "DANGER: slack ")
expect Str.contains(view(run(7, ["roll", "roll", "roll"])), "DANGER: no rerolls left")
expect Str.contains(view(run(7, ["hint"])), "Hint (1/3 used): roll first")
expect {
    hinted = run(7, ["roll", "hint"])
    hinted.hints == 1 and hinted.rolls == 1 and Str.contains(view(hinted), "Hint (1/3 used): hold the 2 dice showing 4")
}
expect {
    capped = run(7, ["hint", "hint", "hint", "hint"])
    capped.hints == 3 and capped.rolls == 0 and Str.contains(view(capped), "Notice: hints exhausted (3/3)")
}
expect Str.contains(view(run(7, ["next"])), "Notice: not available now") and run(7, ["next"]).level == 1

# Win to completion: beating the target, then Next banks the score and
# raises the level and target; Reset then preserves that setup.
win_setup : Model
win_setup = { difficulty: "normal", seed: 9, rng: 12345, dice: [6, 6, 6, 6, 6], held: none_held, rolls: 1, scores: [3, 6, 9, 12, 15, 18, 20, 20, 25, 30, 40, 50, unused], level: 1, bank: 0, hints: 0, notice: 0 }

expect {
    won_game = update(win_setup, 1, "[Chance]")
    over(won_game) and won(won_game) and total(won_game.scores) == 313 and grade_of(won_game) == "S" and Str.contains(view(won_game), "WIN with 313 (grade S)") and Str.contains(records(won_game), "\"result\":\"win\"")
}
expect {
    advanced = update(update(win_setup, 1, "chance"), 1, "[Next]")
    advanced.level == 2 and advanced.bank == 313 and target_of(advanced.level) == 175 and advanced.rolls == 0 and List.all(advanced.scores, |s| s == unused) and Str.contains(view(advanced), "GOAL: Level 2 target 175")
}
expect {
    advanced = update(update(win_setup, 1, "chance"), 1, "next")
    played = update(update(advanced, 1, "roll"), 1, "hint")
    reset_game = update(played, 1, "[Reset]")
    reset_game.level == 2 and reset_game.bank == 313 and reset_game.hints == 1 and reset_game.seed == advanced.seed and reset_game.rolls == 0 and List.all(reset_game.scores, |s| s == unused)
}

# Lose to completion: missing the target grades D, and Next retries the
# same level with the bank untouched and hints refilled.
lose_setup : Model
lose_setup = { difficulty: "normal", seed: 9, rng: 12345, dice: [1, 1, 1, 1, 1], held: none_held, rolls: 1, scores: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, unused], level: 1, bank: 40, hints: 2, notice: 0 }

expect {
    lost_game = update(lose_setup, 1, "chance")
    over(lost_game) and !won(lost_game) and total(lost_game.scores) == 5 and grade_of(lost_game) == "D" and Str.contains(view(lost_game), "LOSE with 5 (grade D)") and Str.contains(view(lost_game), "DANGER: target missed by 145")
}
expect {
    retried = update(update(lose_setup, 1, "chance"), 1, "[Next]")
    retried.level == 1 and retried.bank == 40 and retried.hints == 0 and retried.rolls == 0 and List.all(retried.scores, |s| s == unused)
}
# A snapshot taken mid-setup round-trips level, bank, hints and notice.
expect {
    advanced = update(update(win_setup, 1, "chance"), 1, "next")
    hinted = update(advanced, 1, "hint")
    restore(snapshot(hinted)) == hinted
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

expect {
    rolled = run(0, ["roll"])
    rolled.dice == [4, 1, 6, 3, 1] and rolled.rng == 17042631632679757710
}
