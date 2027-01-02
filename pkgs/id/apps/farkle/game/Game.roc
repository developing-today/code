import lib.RocJson
import rng.Rng
import lib.RocText
import primitives.Cohort

# A two-player game of Farkle with six dice, first to 10,000 points.
#
# On a turn the player rolls the dice, sets aside at least one scoring
# combination, then either rolls the rest again or banks the points
# gathered this turn. A roll with nothing that scores is a farkle: the
# turn's points are lost and play passes to the other player. Setting
# aside all six dice ("hot dice") lets the next roll use all six again.
# The dice come from a xorshift generator seeded by the host, so a game
# replays the same rolls from the same seed on every peer.
#
# Scoring: a single 1 is 100 and a single 5 is 50; three of a kind is the
# face times 100 (three 1s are 1,000), and each die past three doubles it;
# a 1-6 straight or three pairs among six dice is 1,500. Every die set
# aside has to score.
#
# Inputs (case-insensitive, brackets optional): "roll", "bank", "keep"
# (the selected dice), "k" and the positions of the dice to set aside
# ("k15" keeps the first and fifth dice shown), "t<position>" to toggle a
# selection, "hint" (three per match), clicks on a die or on the roll,
# bank and keep buttons, "next" after a win (a harder target) and
# "reset" (same seed and level). Every rejected input explains itself in
# a notice and changes nothing else.

Model : {
    seed : U64,
    rng : U64,
    dice : List(U64),
    left : U64,
    turn_points : U64,
    x_score : U64,
    o_score : U64,
    turn : Str,
    phase : Str,
    winner : Str,
    farkled : Str,
    selected : List(U64),
    notice : Str,
    hints : U64,
    level : U64,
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

## Level 1 is the classic first-to-10,000; each next level after a win
## raises the target by 5,000 (capped at level 9).
target_for : U64 -> U64
target_for = |level| 10000 + (if level > 1 { level - 1 } else { 0 }) * 5000

max_hints : U64
max_hints = 3

init : U64 -> Model
init = |seed| {
    rng = Rng.initialize(seed)
    { difficulty: "normal", seed: seed, rng: rng, dice: [], left: 6, turn_points: 0, x_score: 0, o_score: 0, turn: "X", phase: "roll", winner: "", farkled: "", selected: [], notice: "", hints: 0, level: 1 }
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
id_cohort_base_update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    action = action_of(canonical_of(trimmed))
    if action == "ignore" {
        model
    } else if action == "reset" {
        { ..init(model.seed), level: model.level }
    } else if action == "next" {
        if model.winner == "" {
            { ..model, notice: "next is only available after someone wins - finish this match first" }
        } else if model.level >= 9 {
            { ..model, notice: "level 9 is the top level - reset to play it again" }
        } else {
            fresh = init(model.seed + model.level * 2654435761)
            { ..fresh, seed: model.seed, level: model.level + 1, notice: "level ${(model.level + 1).to_str()} - first to ${target_for(model.level + 1).to_str()}" }
        }
    } else if model.winner != "" {
        { ..model, notice: "the match is over - type next for a harder match or reset to replay this level" }
    } else if action == "hint" {
        hint(model)
    } else if action == "roll" {
        if model.phase == "roll" or model.phase == "decide" {
            roll(model)
        } else {
            { ..model, notice: "you must keep at least one scoring die before rolling again (k plus positions, e.g. k2)" }
        }
    } else if action == "bank" {
        if model.phase == "decide" {
            bank(model)
        } else if model.phase == "keep" {
            { ..model, notice: "keep a scoring die first, then bank - nothing is banked yet this roll" }
        } else {
            { ..model, notice: "nothing to bank yet - roll first" }
        }
    } else if action == "confirm" or action == "keep" {
        if model.phase == "keep" {
            if List.len(model.selected) == 0 {
                { ..model, notice: "no dice selected - click dice or type t<position> to select, or k<positions> to keep directly" }
            } else {
                keep(model, keep_action(model.selected))
            }
        } else {
            { ..model, notice: "nothing to keep right now - roll first" }
        }
    } else if model.phase == "keep" {
        keep_phase(model, action)
    } else if is_toggle(action) or is_keep_action(action) {
        { ..model, notice: "no dice to choose from right now - roll first" }
    } else if action == "deadclick" {
        { ..model, notice: "that click missed the dice and buttons" }
    } else {
        { ..model, notice: "unknown command \"${trimmed}\" - try roll, bank, keep, k<positions>, hint, next or reset" }
    }
}

## Case-insensitive aliases, canonicalised before anything records the
## input: brackets, capitals and synonyms all become the one spelling.
## Pointer JSON passes through untouched.
canonical_of : Str -> Str
canonical_of = |ev| {
    bytes = Str.to_utf8(ev)
    first = byte_at(bytes, 0)
    if first == 123 {
        ev
    } else {
        lowered = RocText.text_of(List.map(bytes, |b| if b >= 65 and b <= 90 b + 32 else b))
        unbracketed = if Str.starts_with(lowered, "[") and Str.ends_with(lowered, "]") and List.len(bytes) > 2 {
            RocText.text_of(List.drop_last(List.drop_first(Str.to_utf8(lowered), 1), 1))
        } else {
            lowered
        }
        if unbracketed == "r" {
            "roll"
        } else if unbracketed == "b" {
            "bank"
        } else if unbracketed == "h" or unbracketed == "help" {
            "hint"
        } else if unbracketed == "n" {
            "next"
        } else if unbracketed == "restart" {
            "reset"
        } else if unbracketed == "ok" or unbracketed == "done" {
            "confirm"
        } else if Str.starts_with(unbracketed, "keep ") {
            "k${RocText.text_of(List.keep_if(List.drop_first(Str.to_utf8(unbracketed), 5), |b| b >= 49 and b <= 54))}"
        } else {
            unbracketed
        }
    }
}

is_toggle : Str -> Bool
is_toggle = |action| Str.starts_with(action, "t") and List.len(Str.to_utf8(action)) >= 2

is_keep_action : Str -> Bool
is_keep_action = |action| Str.starts_with(action, "k")

## A hint costs one of only three per match and only ever reasons about
## the dice already showing and the public farkle odds - never the
## generator state, so it cannot leak the next roll.
hint : Model -> Model
hint = |model|
    if model.phase == "roll" {
        { ..model, notice: "roll first - a hint can judge the dice once they are showing (no hint spent)" }
    } else if model.hints >= max_hints {
        { ..model, notice: "no hints left this match (3 per match) - trust the dice" }
    } else if model.phase == "keep" {
        best = best_keep(model.dice)
        { ..model, hints: model.hints + 1, notice: "Hint (${(max_hints - model.hints - 1).to_str()} left): keep ${best} - the best scoring set showing" }
    } else {
        dice_next = if model.left == 0 6 else model.left
        advice = if model.turn_points >= 500 or (dice_next <= 2 and model.turn_points >= 300) {
            "banking looks wise"
        } else {
            "rolling again is reasonable"
        }
        { ..model, hints: model.hints + 1, notice: "Hint (${(max_hints - model.hints - 1).to_str()} left): ${advice} - farkle risk on ${dice_next.to_str()} dice is about ${farkle_risk(dice_next)}" }
    }

## Public farkle odds by dice rolled, rounded.
farkle_risk : U64 -> Str
farkle_risk = |n|
    if n <= 1 {
        "67%"
    } else if n == 2 {
        "44%"
    } else if n == 3 {
        "28%"
    } else if n == 4 {
        "16%"
    } else if n == 5 {
        "8%"
    } else {
        "2%"
    }

## Positions of the highest-scoring set among the dice showing (ties go
## to the set that leaves more dice to roll).
best_keep : List(U64) -> Str
best_keep = |dice| {
    singles = List.keep_if(List.map_with_index(dice, |d, i| { die: d, position: i + 1 }), |e| e.die == 1 or e.die == 5)
    single_positions = List.map(singles, |e| e.position)
    all_positions = List.map_with_index(dice, |_d, i| i + 1)
    face_candidates = List.map([1, 2, 3, 4, 5, 6], |face| {
        of_face = List.map(List.keep_if(List.map_with_index(dice, |d, i| { die: d, position: i + 1 }), |e| e.die == face), |e| e.position)
        if List.len(of_face) >= 3 {
            List.fold(single_positions, of_face, |acc, p| if List.len(List.keep_if(acc, |q| q == p)) > 0 acc else List.append(acc, p))
        } else {
            []
        }
    })
    candidates = List.append(List.append(face_candidates, single_positions), all_positions)
    best = List.fold(candidates, { positions: [], points: 0 }, |acc, positions| {
        points = selection_score(List.map(positions, |p| die_at(dice, p - 1)))
        if points > acc.points or (points == acc.points and points > 0 and List.len(positions) < List.len(acc.positions)) {
            { positions: positions, points: points }
        } else {
            acc
        }
    })
    "${keep_action(best.positions)} for ${best.points.to_str()}"
}

## Roll the dice still in play (all six at the start of a turn or after
## hot dice). A roll with nothing that scores ends the turn as a farkle.
roll : Model -> Model
roll = |model| {
    count = if model.left == 0 6 else model.left
    result = List.fold(
        List.drop_last(six_slots, 6 - count),
        { rng: model.rng, dice: [] },
        |acc, _i| {
            next = Rng.roll_six(acc.rng)
            { rng: next.state, dice: List.append(acc.dice, next.face) }
        },
    )
    if scores_anything(result.dice) {
        { ..model, rng: result.rng, dice: result.dice, left: count, phase: "keep", farkled: "", notice: "" }
    } else {
        { ..model, rng: result.rng, dice: [], left: 6, turn_points: 0, turn: other(model.turn), phase: "roll", farkled: model.turn, notice: "${model.turn} farkled and lost ${model.turn_points.to_str()} turn points" }
    }
}

## Set aside the dice at the given positions ("k" then digits 1-6, with spaces
## or commas between them if you like). Every chosen die has to score, or
## nothing happens.
keep : Model, Str -> Model
keep = |model, action| {
    bytes = Str.to_utf8(action)
    digits = List.keep_if(List.drop_first(bytes, 1), |b| b != 32 and b != 44)
    in_range = List.all(digits, |b| b >= 49 and b <= 54)
    # Only digits have a position: subtracting 48 from anything lower overflows.
    positions = if in_range { List.map(digits, |b| b.to_u64() - 48) } else { [] }
    first_is_k = match List.first(bytes) {
        Ok(b) => b == 107
        Err(_) => Bool.False
    }
    distinct = List.all(positions, |p| List.len(List.keep_if(positions, |q| q == p)) == 1)
    shown = List.len(model.dice)
    if !first_is_k or List.len(positions) == 0 or !in_range or !distinct or !List.all(positions, |p| p <= shown) {
        { ..model, notice: "keep needs distinct positions of dice showing, e.g. k2 or k15 - nothing was kept" }
    } else {
        chosen = List.map(positions, |p| die_at(model.dice, p - 1))
        points = selection_score(chosen)
        if points == 0 {
            { ..model, notice: "those dice do not all score (1s, 5s, three of a kind, straight or three pairs) - nothing was kept" }
        } else {
            rest = List.keep_if(
                List.map_with_index(model.dice, |d, i| { die: d, position: i + 1 }),
                |entry| List.all(positions, |p| p != entry.position),
            )
            remaining = List.map(rest, |entry| entry.die)
            hot = if List.len(remaining) == 0 " - hot dice, roll all six again" else ""
            { ..model, dice: remaining, left: List.len(remaining), turn_points: model.turn_points + points, phase: "decide", selected: [], notice: "kept ${points.to_str()} points${hot}" }
        }
    }
}

## Bank the turn's points; reaching the target wins.
bank : Model -> Model
bank = |model| {
    x_score = if model.turn == "X" model.x_score + model.turn_points else model.x_score
    o_score = if model.turn == "O" model.o_score + model.turn_points else model.o_score
    banked = if model.turn == "X" x_score else o_score
    if banked >= target_for(model.level) {
        { ..model, dice: [], left: 6, turn_points: 0, x_score: x_score, o_score: o_score, phase: "over", winner: model.turn, farkled: "", notice: "${model.turn} banked ${model.turn_points.to_str()} and wins the match" }
    } else {
        { ..model, dice: [], left: 6, turn_points: 0, x_score: x_score, o_score: o_score, turn: other(model.turn), phase: "roll", farkled: "", notice: "${model.turn} banked ${model.turn_points.to_str()} points" }
    }
}

## The dice in play (four columns each, so a click at column x is die
## x / 4 + 1), the buttons, the scores, the turn so far, then what comes
## next and who last farkled.
view : Model -> Str
view = |model| {
    dice = (List.fold(model.dice, { text: "", position: 1 }, |acc, d| {
        marked = if List.len(List.keep_if(model.selected, |p| p == acc.position)) > 0 {
            "[${d.to_str()}] "
        } else {
            " ${d.to_str()}  "
        }
        { text: "${acc.text}${marked}", position: acc.position + 1 }
    })).text
    preview = selection_score(List.map(model.selected, |p| die_at(model.dice, p - 1)))
    turn = if model.winner != "" "-" else model.turn
    next = if model.winner != "" {
        "winner=${model.winner}"
    } else if model.phase == "keep" {
        "next=keep keep_score=${preview.to_str()}"
    } else if model.phase == "decide" {
        "next=roll or bank"
    } else {
        "next=roll"
    }
    note = if model.farkled != "" " (${model.farkled} farkled)" else ""
    buttons = if model.winner != "" {
        "Buttons: [next, reset]"
    } else if model.phase == "keep" {
        "Buttons: [keep, hint, reset]"
    } else if model.phase == "decide" {
        "Buttons: [roll, bank, hint, reset]"
    } else {
        "Buttons: [roll, hint, reset]"
    }
    goal = "Goal: first to bank ${target_for(model.level).to_str()} points wins (level ${model.level.to_str()}); keep scoring dice each roll or farkle and lose the turn"
    opponent_score = if model.turn == "X" model.o_score else model.x_score
    dice_next = if model.left == 0 6 else model.left
    danger = if model.winner != "" {
        ""
    } else if opponent_score + 2000 >= target_for(model.level) {
        "\nDANGER: ${other(model.turn)} is within 2,000 of winning - bank safely or chase big turns"
    } else if model.phase == "decide" and dice_next <= 2 and model.turn_points >= 300 {
        "\nDANGER: farkle risk on ${dice_next.to_str()} dice is about ${farkle_risk(dice_next)} and ${model.turn_points.to_str()} turn points are at stake - bank to keep them"
    } else {
        ""
    }
    grade = if model.winner != "" "\nGrade: ${grade_of(model)}" else ""
    notice_line = if model.notice != "" "\n${model.notice}" else ""
    "${dice}\n[roll] [bank] [keep]\nX ${model.x_score.to_str()} | O ${model.o_score.to_str()}\nturn ${turn} ${model.turn_points.to_str()} points ${model.left.to_str()} dice left\n${goal}\n${buttons}\n${next}${note}${danger}${grade}${notice_line}"
}

## Winner's grade from the margin, docked for hints spent.
grade_of : Model -> Str
grade_of = |model| {
    winner_score = if model.winner == "X" model.x_score else model.o_score
    loser_score = if model.winner == "X" model.o_score else model.x_score
    margin = if winner_score > loser_score winner_score - loser_score else 0
    docked = if margin > model.hints * 500 margin - model.hints * 500 else 0
    if docked >= 4000 {
        "S"
    } else if docked >= 2500 {
        "A"
    } else if docked >= 1200 {
        "B"
    } else if docked >= 400 {
        "C"
    } else {
        "D"
    }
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
        id_scale_json_u64_all(raw, "\"X\":", d, "")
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
    outcome = if model.winner != "" model.winner else "in_progress"
    score_text = "${model.x_score.to_str()}-${model.o_score.to_str()}"
    summary = if model.winner != "" {
        "${model.winner} wins ${score_text}"
    } else {
        "In progress (${score_text})"
    }
    encode_or_crash(
        RocJson.Object([
            { key: "dice", value: RocJson.Array(List.map(model.dice, |d| RocJson.Number(d.to_str()))) },
            { key: "turn", value: RocJson.String(model.turn) },
            { key: "phase", value: RocJson.String(model.phase) },
            { key: "turn_points", value: RocJson.Number(model.turn_points.to_str()) },
            { key: "scores", value: RocJson.Object([{ key: "X", value: RocJson.Number(model.x_score.to_str()) }, { key: "O", value: RocJson.Number(model.o_score.to_str()) }]) },
            { key: "winner", value: RocJson.String(model.winner) },
            { key: "level", value: RocJson.Number(model.level.to_str()) },
            { key: "target", value: RocJson.Number(target_for(model.level).to_str()) },
            { key: "hints_used", value: RocJson.Number(model.hints.to_str()) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("farkle") },
                    { key: "result_kind", value: RocJson.String("match") },
                    { key: "players", value: RocJson.Array([RocJson.String("X"), RocJson.String("O")]) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "summary", value: RocJson.String(summary) },
                ]),
            },
        ]),
    )
}

## A snapshot is fixed width: the side to move, the phase (r, k, d or o),
## the dice left, the dice shown (padded with 0 to six), the turn's points
## and both scores as five digits, who last farkled (or -), then the
## generator state and the seed as twenty digits each.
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
    phase = if model.phase == "keep" {
        "k"
    } else if model.phase == "decide" {
        "d"
    } else if model.phase == "over" {
        "o"
    } else {
        "r"
    }
    dice = (List.fold(model.dice, { text: "", position: 1 }, |acc, d| {
        ch = if List.len(List.keep_if(model.selected, |p| p == acc.position)) > 0 {
            match List.get(["a", "b", "c", "d", "e", "f"], d - 1) {
                Ok(s) => s
                Err(_) => "0"
            }
        } else {
            d.to_str()
        }
        { text: "${acc.text}${ch}", position: acc.position + 1 }
    })).text
    padding = RocText.text_of(List.drop_last(twenty_zeros, 14 + List.len(model.dice)))
    farkled = if model.farkled == "" "-" else model.farkled
    base = "${model.turn}${phase}${model.left.to_str()}${dice}${padding}${RocText.zero_pad(model.turn_points, 5)}${RocText.zero_pad(model.x_score, 5)}${RocText.zero_pad(model.o_score, 5)}${farkled}${RocText.zero_pad(model.rng, 20)}${RocText.zero_pad(model.seed, 20)}"
    # Additive suffix only when there is something to add, so a plain
    # level-1 game with no hints or notice snapshots byte-identically
    # to the legacy form and old snapshots still restore.
    if model.level == 1 and model.hints == 0 and model.notice == "" {
        base
    } else {
        "${base};${RocText.zero_pad(model.level, 2)};${model.hints.to_str()};${model.notice}"
    }
}

## A snapshot is only taken back if play could leave it: a known side and
## phase, dice shown only when there is a choice to make and all of them
## left in play, points in steps of 50, and a winner only past the target.
## Anything else restores a new game.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    turn = byte_str(bytes, 0)
    phase_code = byte_str(bytes, 1)
    left = digit_at(bytes, 2)
    shown = List.keep_if(List.map([3, 4, 5, 6, 7, 8], |i| face_at(bytes, i)), |d| d != 0)
    selected = List.keep_if([1, 2, 3, 4, 5, 6], |p| byte_at(bytes, p + 2) >= 97 and byte_at(bytes, p + 2) <= 102)
    padded_ok = List.all([3, 4, 5, 6, 7, 8], |i| {
        b = byte_at(bytes, i)
        (b == 48 or (b >= 49 and b <= 54) or (b >= 97 and b <= 102)) and ((i - 3 < List.len(shown)) == (face_at(bytes, i) != 0))
    })
    turn_points = number_at(bytes, 9, 5)
    x_score = number_at(bytes, 14, 5)
    o_score = number_at(bytes, 19, 5)
    farkled = byte_str(bytes, 24)
    rng = number_at(bytes, 25, 20)
    seed = number_at(bytes, 45, 20)
    phase = if phase_code == "k" {
        "keep"
    } else if phase_code == "d" {
        "decide"
    } else if phase_code == "o" {
        "over"
    } else if phase_code == "r" {
        "roll"
    } else {
        ""
    }
    count = List.len(shown)
    fifty = turn_points % 50 == 0 and x_score % 50 == 0 and o_score % 50 == 0
    mover = if turn == "X" x_score else o_score
    has_suffix = List.len(bytes) > 65
    level = if has_suffix digit_at(bytes, 66) * 10 + digit_at(bytes, 67) else 1
    hints = if has_suffix digit_at(bytes, 69) else 0
    notice = if has_suffix RocText.text_of(List.drop_first(bytes, 71)) else ""
    suffix_ok = !has_suffix or (List.len(bytes) >= 71 and byte_at(bytes, 65) == 59 and byte_at(bytes, 68) == 59 and byte_at(bytes, 70) == 59 and level >= 1 and level <= 9 and hints <= max_hints)
    shape_ok = (List.len(bytes) == 65 or has_suffix) and suffix_ok and (turn == "X" or turn == "O") and phase != "" and left <= 6 and padded_ok and fifty and rng != 0 and (phase == "keep" or List.len(selected) == 0)
    farkle_ok = farkled == "-" or farkled == "X" or farkled == "O"
    phase_ok = if phase == "roll" {
        count == 0 and left == 6 and turn_points == 0
    } else if phase == "keep" {
        count >= 1 and count == left and scores_anything(shown)
    } else if phase == "decide" {
        count == left and turn_points > 0
    } else {
        count == 0 and turn_points == 0 and mover >= target_for(level)
    }
    below = (phase == "over") or (x_score < target_for(level) and o_score < target_for(level))
    if !shape_ok or !farkle_ok or !phase_ok or !below {
        init(0)
    } else {
        winner = if phase == "over" turn else ""
        who = if farkled == "-" "" else farkled
        { seed: seed, rng: rng, dice: shown, left: left, turn_points: turn_points, x_score: x_score, o_score: o_score, turn: turn, phase: phase, winner: winner, farkled: who, selected: selected, notice: notice, hints: hints, level: level, difficulty: "normal" }
    }
}

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "farkle attempted to encode an invalid or oversized JSON value"
}

## A non-negative integer field; 255 when absent or not a U64.

## One entry per die rolled; only the count matters.
six_slots : List(U64)
six_slots = [1, 2, 3, 4, 5, 6]

## The fourth, fifth and sixth die of a kind, each doubling the set.
extra_dice : List(U64)
extra_dice = [4, 5, 6]

other : Str -> Str
other = |turn| if turn == "X" "O" else "X"

byte_str : List(U8), U64 -> Str
byte_str = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => RocText.text_of([b])
        Err(_) => ""
    }

die_at : List(U64), U64 -> U64
die_at = |dice, i|
    match List.get(dice, i) {
        Ok(d) => d
        Err(_) => 0
    }

## How many of `dice` show `face`.
face_count : List(U64), U64 -> U64
face_count = |dice, face| List.len(List.keep_if(dice, |d| d == face))

counts_of : List(U64) -> List(U64)
counts_of = |dice| List.map([1, 2, 3, 4, 5, 6], |face| face_count(dice, face))

## Six dice showing every face, or three pairs.
six_dice_special : List(U64) -> Bool
six_dice_special = |dice| {
    counts = counts_of(dice)
    List.len(dice) == 6 and (List.all(counts, |c| c == 1) or List.all(counts, |c| c == 0 or c == 2))
}

## Whether a roll holds anything that scores; if not, it is a farkle.
scores_anything : List(U64) -> Bool
scores_anything = |dice| {
    counts = counts_of(dice)
    face_count(dice, 1) > 0 or face_count(dice, 5) > 0 or !List.all(counts, |c| c < 3) or six_dice_special(dice)
}

## Three or more of a kind: the face times 100 (1,000 for ones), doubled
## for each die past three.
set_score : U64, U64 -> U64
set_score = |face, n| {
    base = if face == 1 1000 else face * 100
    List.fold(List.drop_last(extra_dice, 6 - n), base, |acc, _extra| acc * 2)
}

## The points for setting aside exactly `dice`; 0 when any of them does not
## score.
selection_score : List(U64) -> U64
selection_score = |dice|
    if List.len(dice) == 0 {
        0
    } else if six_dice_special(dice) {
        1500
    } else {
        result = List.fold(
            [1, 2, 3, 4, 5, 6],
            { points: 0, valid: Bool.True },
            |acc, face| {
                n = face_count(dice, face)
                if n >= 3 {
                    { points: acc.points + set_score(face, n), valid: acc.valid }
                } else if face == 1 {
                    { points: acc.points + 100 * n, valid: acc.valid }
                } else if face == 5 {
                    { points: acc.points + 50 * n, valid: acc.valid }
                } else if n > 0 {
                    { points: acc.points, valid: Bool.False }
                } else {
                    acc
                }
            },
        )
        if result.valid result.points else 0
    }

## What an input asks for: "roll", "bank", a keep ("k" and positions), or a
## click turned into one of those.
action_of : Str -> Str
action_of = |ev|
    match RocJson.decode(ev) {
        Ok(doc) => click_action(doc)
        Err(_) => ev
    }

## The keep action naming exactly the selected positions.
keep_action : List(U64) -> Str
keep_action = |positions| List.fold(positions, "k", |acc, p| "${acc}${p.to_str()}")

## In the keep phase, "t<position>" toggles a die in or out of the
## selection (what a die click sends); anything else is a keep action.
keep_phase : Model, Str -> Model
keep_phase = |model, action| {
    first_is_t = match List.first(Str.to_utf8(action)) {
        Ok(b) => b == 116
        Err(_) => Bool.False
    }
    if first_is_t {
        toggle(model, action)
    } else if is_keep_action(action) {
        keep(model, action)
    } else {
        { ..model, notice: "unknown command \"${action}\" - keep scoring dice with k<positions>, or select with t<position> then keep" }
    }
}

toggle : Model, Str -> Model
toggle = |model, action| {
    bytes = Str.to_utf8(action)
    digit = digit_at(bytes, 1)
    if List.len(bytes) != 2 or digit < 1 or digit > List.len(model.dice) {
        { ..model, notice: "t needs one position of a die showing, e.g. t2 - selection unchanged" }
    } else if List.len(List.keep_if(model.selected, |p| p == digit)) > 0 {
        { ..model, selected: List.keep_if(model.selected, |p| p != digit), notice: "" }
    } else {
        { ..model, selected: List.append(model.selected, digit), notice: "" }
    }
}

## A primary click: die i of row 0 (four columns per die) selects that die,
## and the buttons on row 1 roll (columns 0-5) or bank (columns 7-12).
## Only the click-classified primary `release` counts.
click_action : RocJson -> Str
click_action = |doc| {
    is_release = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release"
    is_click = is_release and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
    x = RocJson.get_number_u64_or(doc, "x", 255)
    y = RocJson.get_number_u64_or(doc, "y", 255)
    die = x / 4 + 1
    if !is_click {
        "ignore"
    } else if y == 0 and x <= 23 {
        "t${die.to_str()}"
    } else if y == 1 and x <= 5 {
        "roll"
    } else if y == 1 and x >= 7 and x <= 12 {
        "bank"
    } else if y == 1 and x >= 14 and x <= 19 {
        "confirm"
    } else {
        "deadclick"
    }
}

## A decimal digit at `index`; 99 when it is not a digit.
digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(d) => if d >= 48 and d <= 57 d.to_u64() - 48 else 99
        Err(_) => 99
    }

## The byte at `index` as a number; 0 when absent.
byte_at : List(U8), U64 -> U64
byte_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => b.to_u64()
        Err(_) => 0
    }

## A die face in a snapshot slot: a digit, or a letter a-f for a selected
## die showing 1-6; 0 for padding or anything else.
face_at : List(U8), U64 -> U64
face_at = |bytes, index| {
    b = byte_at(bytes, index)
    if b >= 49 and b <= 54 b - 48 else if b >= 97 and b <= 102 b - 96 else 0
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

expect init(3).phase == "roll" and init(3).dice == [] and init(3).left == 6

# Scoring sets aside only dice that all score.
expect selection_score([1]) == 100 and selection_score([5]) == 50 and selection_score([1, 5]) == 150
expect selection_score([1, 1, 1]) == 1000 and selection_score([2, 2, 2]) == 200 and selection_score([2, 2, 2, 2]) == 400
expect selection_score([5, 5, 5, 5, 5, 5]) == 4000 and selection_score([3, 3, 3, 3, 3]) == 1200
expect selection_score([1, 2, 3, 4, 5, 6]) == 1500 and selection_score([2, 2, 3, 3, 4, 4]) == 1500
expect selection_score([1, 5, 2]) == 0 and selection_score([2, 2]) == 0 and selection_score([]) == 0
expect scores_anything([2, 3, 4, 6, 6, 2]) == Bool.False and scores_anything([2, 3, 4, 6, 6, 5])
expect scores_anything([2, 2, 3, 3, 4, 4]) and scores_anything([4, 4, 4, 2])

# A roll shows dice from the seed; keeping scoring dice moves to a choice.
expect run(3, ["roll"]).dice  == [4, 1, 4, 2, 6, 3] and run(3, ["roll"]).phase == "keep"
expect view(run(3, ["roll"])) == " 4   1   4   2   6   3  \n[roll] [bank] [keep]\nX 0 | O 0\nturn X 0 points 6 dice left\nGoal: first to bank 10000 points wins (level 1); keep scoring dice each roll or farkle and lose the turn\nButtons: [keep, hint, reset]\nnext=keep keep_score=0"

# Text that is not a list of dice is refused with a notice, whatever bytes
# it holds, and changes nothing else (no silent no-ops).
expect List.all(["X 0", "k 0", "k/", "k!", "k", "k 7", "1 3"], |text| {
    refused = run(3, ["roll", text])
    refused.dice == run(3, ["roll"]).dice and refused.phase == "keep" and refused.turn_points == 0 and refused.notice != ""
})
expect run(5, ["roll", "k 1, 2, 4 5 6"]) == run(5, ["roll", "k12456"]) and run(5, ["roll", "k12456"]).phase == "decide"
expect {
    kept = run(3, ["roll", "k2"])
    kept.dice == [4, 4, 2, 6, 3] and kept.turn_points == 100 and kept.left == 5 and kept.phase == "decide"
}
expect (run(3, ["roll", "k1"])).notice != "" and (run(3, ["roll", "k1"])).turn_points == 0
expect (run(3, ["roll", "k22"])).notice != "" and (run(3, ["roll", "k22"])).turn_points == 0
expect (run(3, ["roll", "k7"])).notice != "" and (run(3, ["roll", "k7"])).turn_points == 0
expect (run(3, ["roll", "k"])).notice != "" and (run(3, ["roll", "k"])).turn_points == 0
expect (run(3, ["roll", "bank"])).notice != "" and (run(3, ["roll", "bank"])).turn_points == 0
expect (run(3, ["bank"])).notice != "" and (run(3, ["bank"])).turn_points == 0
expect (run(3, ["roll", "roll"])).notice != "" and (run(3, ["roll", "roll"])).turn_points == 0
expect run(3, ["roll", "k2", "bank"]).x_score == 100 and run(3, ["roll", "k2", "bank"]).turn == "O"

# A roll with nothing that scores is a farkle: the turn's points are lost.
expect {
    before = run(5, ["roll", "k12456", "bank", "roll", "k1456", "bank", "roll", "k135", "bank", "roll", "k23456", "bank", "roll", "k36", "roll", "k1234", "bank", "roll", "k12356", "bank", "roll", "k2356", "bank", "roll", "k235", "roll", "k2", "roll", "k2", "bank", "roll", "k1235", "bank", "roll", "k234"])
    after = run(5, ["roll", "k12456", "bank", "roll", "k1456", "bank", "roll", "k135", "bank", "roll", "k23456", "bank", "roll", "k36", "roll", "k1234", "bank", "roll", "k12356", "bank", "roll", "k2356", "bank", "roll", "k235", "roll", "k2", "roll", "k2", "bank", "roll", "k1235", "bank", "roll", "k234", "roll"])
    before.turn_points == 200 and after.turn_points == 0 and after.farkled == "O" and after.turn != before.turn and after.phase == "roll"
}

# A whole game to 10,000.
whole : Model
whole = run(5, ["roll", "k12456", "bank", "roll", "k1456", "bank", "roll", "k135", "bank", "roll", "k23456", "bank", "roll", "k36", "roll", "k1234", "bank", "roll", "k12356", "bank", "roll", "k2356", "bank", "roll", "k235", "roll", "k2", "roll", "k2", "bank", "roll", "k1235", "bank", "roll", "k234", "roll", "roll", "k12456", "bank", "roll", "k123", "bank", "roll", "k1236", "bank", "roll", "k25", "roll", "k12", "roll", "k2", "bank", "roll", "k3456", "bank", "roll", "k1456", "bank", "roll", "k12456", "bank", "roll", "k45", "roll", "k13", "bank", "roll", "k134", "roll", "k2", "roll", "roll", "k56", "roll", "k1", "roll", "k3", "bank", "roll", "k45", "roll", "k3", "bank", "roll", "k235", "roll", "roll", "k156", "roll", "k2", "bank", "roll", "k123456", "bank", "roll", "k1235", "bank", "roll", "k34", "roll", "k124", "bank", "roll", "k236", "roll", "k1", "roll", "k12", "bank", "roll", "k5", "roll", "k13", "roll", "k2", "bank", "roll", "k135", "bank", "roll", "k235", "roll", "k1", "roll", "roll", "k46", "roll", "k1", "roll", "k2", "bank", "roll", "k126", "bank", "roll", "k125", "roll", "k1", "bank", "roll", "k24", "roll", "k34", "roll", "k12", "bank", "roll", "k234", "roll", "k12", "bank"])

expect whole.winner == "X" and whole.x_score == 10050 and whole.o_score == 8350 and whole.phase == "over"
expect Str.contains(view(whole), "winner=X") and Str.contains(view(whole), "Buttons: [next, reset]") and Str.contains(view(whole), "Grade: B")
expect update(whole, 1, "roll").winner == "X" and update(whole, 1, "roll").notice != ""
expect Str.contains(records(whole), "\"summary\":\"X wins 10050-8350\"")
expect Str.contains(records(whole), "\"outcome\":\"X\"")
expect update(whole, 1, "reset") == init(5)

# Banking past the target wins at once.
expect {
    near = restore("Xd3234000001500990000500-0000000000012345678900000000000000000009")
    won = update(near, 1, "bank")
    near.phase == "decide" and won.winner == "X" and won.x_score == 10050
}

# Snapshots round-trip, and states play could not leave restore a new game.
expect snapshot(run(3, ["roll"])) == "Xk6414263000000000000000-1339394665809848985800000000000000000003"
expect restore(snapshot(init(3))) == init(3)
expect restore(snapshot(run(3, ["roll"]))) == run(3, ["roll"])
expect restore(snapshot(run(3, ["roll", "k2"]))) == run(3, ["roll", "k2"])
expect restore(snapshot(whole)) == whole
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect restore("Xz6414263000000000000000-1339394665809848985800000000000000000003") == init(0)
expect restore("Xk6714263000000000000000-1339394665809848985800000000000000000003") == init(0)
expect restore("Xk6414263000100000000000-1339394665809848985800000000000000000003") == init(0)
expect restore("Xo6000000000000900000000-0000000000000000000500000000000000000005") == init(0)

## Pointer clicks: a die keeps that one die; the buttons roll and bank.
click_release = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
press_at = "{\"environment\":\"android\",\"event\":\"press\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":0,\"y\":1}"

expect update(init(3), 1, click_release("2", "1")) == run(3, ["roll"])
expect update(run(3, ["roll"]), 1, click_release("5", "0")).selected == [2] and update(update(run(3, ["roll"]), 1, click_release("5", "0")), 1, click_release("15", "1")) == run(3, ["roll", "k2"])
expect update(run(3, ["roll", "k2"]), 1, click_release("9", "1")) == run(3, ["roll", "k2", "bank"])
expect update(init(3), 1, press_at) == init(3)
expect update(init(3), 1, click_release("6", "1")).notice != "" and update(init(3), 1, click_release("6", "1")).phase == "roll"

# Resume from a mid-game checkpoint: the rest of the game rolls the same
# dice as the game played straight through.
expect {
    checkpoint = run(5, ["roll", "k12456", "bank", "roll", "k1456", "bank", "roll", "k135", "bank", "roll", "k23456", "bank", "roll", "k36", "roll", "k1234", "bank", "roll", "k12356", "bank", "roll", "k2356", "bank", "roll", "k235", "roll", "k2", "roll", "k2", "bank", "roll", "k1235", "bank", "roll", "k234", "roll", "roll", "k12456", "bank", "roll", "k123", "bank", "roll", "k1236", "bank", "roll", "k25", "roll", "k12", "roll", "k2", "bank", "roll", "k3456", "bank", "roll", "k1456", "bank", "roll", "k12456", "bank", "roll", "k45", "roll", "k13", "bank", "roll", "k134", "roll", "k2", "roll", "roll", "k56", "roll", "k1", "roll", "k3", "bank", "roll", "k45"])
    restored = restore(snapshot(checkpoint))
    finished = List.fold(["roll", "k3", "bank", "roll", "k235", "roll", "roll", "k156", "roll", "k2", "bank", "roll", "k123456", "bank", "roll", "k1235", "bank", "roll", "k34", "roll", "k124", "bank", "roll", "k236", "roll", "k1", "roll", "k12", "bank", "roll", "k5", "roll", "k13", "roll", "k2", "bank", "roll", "k135", "bank", "roll", "k235", "roll", "k1", "roll", "roll", "k46", "roll", "k1", "roll", "k2", "bank", "roll", "k126", "bank", "roll", "k125", "roll", "k1", "bank", "roll", "k24", "roll", "k34", "roll", "k12", "bank", "roll", "k234", "roll", "k12", "bank"], restored, |m, ev| update(m, 1, ev))
    restored == checkpoint and finished == whole and records(finished) == records(whole)
}

# Clicking dice selects them and [keep] confirms, so a triple (worthless
# one die at a time) is keepable by click; the selection round-trips.
expect {
    triple = restore("Xk6222155000000000000000-0000000000012345678900000000000000000009")
    picked = List.fold(["t1", "t2", "t3"], triple, |m, ev| update(m, 1, ev))
    kept = update(picked, 1, "confirm")
    triple.dice == [2, 2, 2, 1, 5, 5] and selection_score([2]) == 0
        and picked.selected == [1, 2, 3] and restore(snapshot(picked)) == picked
        and Str.contains(view(picked), "[2] [2] [2]") and Str.contains(view(picked), "keep_score=200")
        and kept.turn_points == 200 and kept.left == 3 and kept.phase == "decide" and kept.selected == []
}
expect {
    m = run(3, ["roll", "t2", "t2"])
    m.selected == [] and update(m, 1, "confirm").notice != "" and update(m, 1, "confirm").dice == m.dice and update(m, 1, "t9").notice != "" and update(m, 1, "t9").selected == []
}

# --- second pass: buttons, aliases, hints, danger, next, losing ---------

# Every declared button label works exactly as typed, in each phase.
expect Str.contains(view(init(3)), "Buttons: [roll, hint, reset]") and Str.contains(view(init(3)), "Goal: first to bank 10000")
expect Str.contains(view(run(3, ["roll", "k2"])), "Buttons: [roll, bank, hint, reset]")
expect run(3, ["roll", "t2", "keep"]) == run(3, ["roll", "k2"])
expect run(3, ["roll", "hint"]).hints == 1 and Str.contains(run(3, ["roll", "hint"]).notice, "keep k2 for 100")
expect update(whole, 1, "next").level == 2 and Str.contains(view(update(whole, 1, "next")), "first to bank 15000")
expect update(update(whole, 1, "next"), 1, "reset").level == 2 and update(update(whole, 1, "next"), 1, "reset").seed == 5
expect run(3, ["next"]).notice != "" and run(3, ["next"]).phase == "roll"

# Aliases are canonical: case, brackets and synonyms play identically.
expect run(3, ["ROLL"]) == run(3, ["roll"]) and run(3, ["Roll", "K2", "[Bank]"]) == run(3, ["roll", "k2", "bank"])
expect run(3, ["roll", "keep 2"]) == run(3, ["roll", "k2"]) and run(3, ["r", "k2", "b"]) == run(3, ["roll", "k2", "bank"])
expect run(3, ["bogus"]).notice != "" and run(3, ["bogus"]).phase == "roll" and run(3, ["bogus"]).x_score == 0

# Hints are capped at three per match and never spent before a roll.
expect run(3, ["hint"]).hints == 0 and run(3, ["hint"]).notice != ""
expect {
    spent = run(3, ["roll", "hint", "hint", "hint", "hint"])
    spent.hints == 3 and Str.contains(spent.notice, "no hints left")
}

# DANGER shows when the opponent is close to winning.
expect Str.contains(view(restore("Xr6000000000000000009000-0000000000012345678900000000000000000009")), "DANGER:")

# Losing is reachable too: O banks past the target and X loses, graded.
expect {
    near_o = restore("Od3234000001500050009950-0000000000012345678900000000000000000009")
    lost = update(near_o, 1, "bank")
    lost.winner == "O" and lost.o_score == 10100 and Str.contains(view(lost), "Grade:")
}

# Legacy snapshots still restore; the additive suffix round-trips hints
# and notices, and a plain game snapshots byte-identically to before.
expect restore("Xk6414263000000000000000-1339394665809848985800000000000000000003") == run(3, ["roll"])
expect restore(snapshot(run(3, ["roll", "hint"]))) == run(3, ["roll", "hint"])
expect snapshot(init(3)) == snapshot(restore(snapshot(init(3))))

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
    sample = "{\"X\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"X\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"X\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"X\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}

expect {
    rolled = run(0, ["roll"])
    rolled.dice == [4, 1, 6, 3, 1, 6] and rolled.rng == 934802809150449857
}
