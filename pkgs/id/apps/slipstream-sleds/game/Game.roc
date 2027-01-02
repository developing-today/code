import lib.RocText
import primitives.Cohort
# Simultaneous two-rider heat race, played as a three-heat campaign.
# Track rounds 4, 8, 12, ... are turns; riders never occupy or block one
# another, so a boost may pass cleanly. Win a heat to advance to a longer
# track against a smarter CPU (and fewer hints); lose, tie, or quit and
# the heat is retried against an eased CPU, priced by an attempt counter
# that docks score and grade. Hints are capped per heat and add priced
# debt (capped) that survives reset, quit, next, and restore, so no
# reset or retry can refund a hint or replay a heat for free. Quit
# forfeits the heat at grade F. Junk or inapplicable input is a loud
# ERROR and changes nothing but the note. The view's Buttons row lists
# only lowercase command tokens that are live in the current state.
Rider : { distance : U64, heat : U64, choice : U8 }
Model : { a : Rider, b : Rider, round : U64, outcome : U8, tape : List(U8), level : U8, score_a : U64, score_b : U64, banked : U64, note : Str, note_code : U64, hints_used : U64, hint_debt : U64, attempt : U64, forfeited : Bool, difficulty : Str }

Game := {}. {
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

coast : U8
coast = 1

draft : U8
draft = 2

boost : U8
boost = 3

carve : U8
carve = 4

# Slope obstacles (ice patches / snowdrifts / rocks) appear on rounds 3, 7, 11, ...
# Carving through an obstacle avoids drag and builds momentum; drafting inside the
# 1-2m slipstream wake behind a rival builds extra speed/heat.
slope_obstacle : U64 -> Bool
slope_obstacle = |round| (round + 1) % 4 == 3

in_slipstream_wake : Rider, Rider -> Bool
in_slipstream_wake = |self, opponent|
    self.distance < opponent.distance and opponent.distance - self.distance <= 2

# Heat 1 is the original 12 m track; heats 2 and 3 stretch the race.
finish_for : U8 -> U64
finish_for = |level| if level == 2 { 16 } else if level == 3 { 20 } else { 12 }

start_rider : Rider
start_rider = { distance: 0, heat: 0, choice: 0 }

fresh_heat : U8, U64 -> Model
fresh_heat = |level, banked| { a: start_rider, b: start_rider, round: 0, outcome: 0, tape: [], level: level, score_a: 0, score_b: 0, banked: banked, note: "", note_code: 0, hints_used: 0, hint_debt: 0, attempt: 0, forfeited: Bool.False, difficulty: "normal" }

init : U64 -> Model
init = |_seed| fresh_heat(1, 0)

debt_cap : U64
debt_cap = 9

attempt_cap : U64
attempt_cap = 9

cap_u64 : U64, U64 -> U64
cap_u64 = |value, cap| if value > cap { cap } else { value }

# A fresh heat carrying the campaign's priced state: hint debt always
# survives, and the attempt counter carries the retry/reset price into
# the re-dealt heat (eased CPU, docked score and grade).
heat_start : U8, U64, U64, U64 -> Model
heat_start = |level, banked, debt, attempt| { ..fresh_heat(level, banked), hint_debt: cap_u64(debt, debt_cap), attempt: cap_u64(attempt, attempt_cap) }

# Hints per heat shrink as the campaign escalates: 3 / 2 / 1.
hint_allowance : U8 -> U64
hint_allowance = |level| if level == 3 { 1 } else if level == 2 { 2 } else { 3 }

hints_left : Model -> U64
hints_left = |m| if m.hints_used >= hint_allowance(m.level) { 0 } else { hint_allowance(m.level) - m.hints_used }

# Reset is live only when there is progress to wipe; at a fresh heat it
# is inapplicable, so it cannot be spammed to shop for an eased CPU.
reset_live : Model -> Bool
reset_live = |m| m.level > 1 or m.banked > 0 or m.round > 0 or m.outcome != 0 or m.a.choice != 0 or m.b.choice != 0

# What a win actually banks: the attempt price is taken once, here, so
# an eased retry win cannot bank the full clean-run score.
bank_gain : Model -> U64
bank_gain = |m| if m.score_a > m.attempt * 25 { m.score_a - m.attempt * 25 } else { 0 }

# Campaign score after priced costs: hint debt docks 10 each and the
# current attempt 25 each (the attempt dock is settled into the banked
# score on a win, so it is never charged twice). A forfeit also gives
# up the current heat's score; banked points from earlier heats stand.
effective_score : Model -> U64
effective_score = |m| {
    total = if m.forfeited { m.banked } else { m.banked + m.score_a }
    dock = m.hint_debt * 10 + m.attempt * 25
    base = if total > dock { total - dock } else { 0 }
    Cohort.difficulty_score_bonus(base, m.difficulty)
}

# Grade from outcome and priced penalty (debt + attempts): a clean win
# is S, each priced point steps down, a tie is D at best, and a loss or
# forfeit is always F. Mid-heat this is the projected grade.
grade_label : Model -> Str
grade_label = |m| {
    penalty = m.hint_debt + m.attempt
    if m.forfeited or m.outcome == 2 {
        "F"
    } else if m.outcome == 3 {
        if penalty >= 3 { "F" } else { "D" }
    } else if penalty == 0 {
        "S"
    } else if penalty == 1 {
        "A"
    } else if penalty == 2 {
        "B"
    } else if penalty == 3 {
        "C"
    } else if penalty <= 5 {
        "D"
    } else {
        "F"
    }
}

turn_round : U64 -> Bool
turn_round = |round| (round + 1) % 4 == 0

# Boost is live on any round once a rider holds 2 heat: +3 in a turn,
# +2 on a straight, so saving it for the turn is a real decision instead
# of the button silently doing nothing three rounds out of four.
valid_choice : Rider, U64, U8 -> Bool
valid_choice = |rider, _round, action|
    action == coast or action == draft or action == carve or (action == boost and rider.heat >= 2)

charge : U64 -> U64
charge = |heat| if heat < 3 { heat + 1 } else { 3 }

# One rider's move against the pre-round positions. Draft is never a
# dead copy of coast: trailing it earns heat, tied on a straight it
# tucks in and stalls to fall behind, tied in a turn it corners for
# heat, and leading it surges +2 by burning 1 heat. Carve dodges
# on-slope obstacles (+2m + 1 heat on obstacle rounds) and cuts cleanly
# out of turbulent wake.
move : Rider, Rider, U64, U8 -> Rider
move = |self, opponent, round, action|
    if action == boost {
        { distance: self.distance + (if turn_round(round) { 3 } else { 2 }), heat: self.heat - 2, choice: 0 }
    } else if action == carve {
        if slope_obstacle(round) {
            { distance: self.distance + 2, heat: charge(self.heat), choice: 0 }
        } else if in_slipstream_wake(self, opponent) {
            { distance: self.distance + 2, heat: self.heat, choice: 0 }
        } else {
            { distance: self.distance + 1, heat: charge(self.heat), choice: 0 }
        }
    } else if action == draft and self.distance < opponent.distance {
        { distance: self.distance + 1, heat: charge(self.heat), choice: 0 }
    } else if action == draft and self.distance == opponent.distance and turn_round(round) {
        { distance: self.distance + 1, heat: charge(self.heat), choice: 0 }
    } else if action == draft and self.distance == opponent.distance {
        { distance: self.distance, heat: self.heat, choice: 0 }
    } else if action == draft and self.heat >= 1 {
        { distance: self.distance + 2, heat: self.heat - 1, choice: 0 }
    } else {
        { distance: self.distance + 1, heat: self.heat, choice: 0 }
    }

# Arcade scoring, all derived from the round so tape replays reproduce
# it exactly: heat earned 10, boost 25 in a turn / 15 on a straight,
# leading surge 15, a clean pass 30, leading out of a turn 15. The
# finish itself pays out in resolve.
gain : Rider, Rider, Rider, Rider, U64, U8 -> U64
gain = |before, opponent_before, after, opponent_after, round, action| {
    heat_gain = if after.heat > before.heat { 10 } else { 0 }
    boost_gain = if action == boost { if turn_round(round) { 25 } else { 15 } } else { 0 }
    surge_gain = if action == draft and before.distance > opponent_before.distance and before.heat >= 1 { 15 } else { 0 }
    pass_gain = if before.distance < opponent_before.distance and after.distance > opponent_after.distance { 30 } else { 0 }
    checkpoint_gain = if turn_round(round) and after.distance > opponent_after.distance { 15 } else { 0 }
    heat_gain + boost_gain + surge_gain + pass_gain + checkpoint_gain
}

# The old distances decide both drafting bonuses before either rider moves.
resolve : Model, U8, U8 -> Model
resolve = |m, action_a, action_b|
    if m.outcome != 0 or !valid_choice(m.a, m.round, action_a) or !valid_choice(m.b, m.round, action_b) {
        m
    } else {
        next_round = m.round + 1
        next_a = move(m.a, m.b, m.round, action_a)
        next_b = move(m.b, m.a, m.round, action_b)
        crossed_a = next_a.distance >= finish_for(m.level)
        crossed_b = next_b.distance >= finish_for(m.level)
        outcome = if crossed_a and crossed_b { 3 } else if crossed_a { 1 } else if crossed_b { 2 } else { 0 }
        margin = if next_a.distance >= next_b.distance { next_a.distance - next_b.distance } else { next_b.distance - next_a.distance }
        speed_bonus = if next_round < 20 { (20 - next_round) * 5 } else { 0 }
        finish_gain_a = if outcome == 1 { 100 + margin * 10 + speed_bonus } else if outcome == 3 { 40 } else { 0 }
        finish_gain_b = if outcome == 2 { 100 + margin * 10 + speed_bonus } else if outcome == 3 { 40 } else { 0 }
        {
            a: next_a,
            b: next_b,
            round: next_round,
            outcome: outcome,
            tape: List.append(List.append(m.tape, action_a), action_b),
            level: m.level,
            score_a: m.score_a + gain(m.a, m.b, next_a, next_b, m.round, action_a) + finish_gain_a,
            score_b: m.score_b + gain(m.b, m.a, next_b, next_a, m.round, action_b) + finish_gain_b,
            banked: m.banked,
            note: "",
            note_code: 0,
            hints_used: m.hints_used,
            hint_debt: m.hint_debt,
            attempt: m.attempt,
            forfeited: m.forfeited,
            difficulty: m.difficulty,
        }
    }

choose : Model, Bool, U8 -> Model
choose = |m, is_a, action|
    if m.outcome != 0 {
        m
    } else if is_a {
        if !valid_choice(m.a, m.round, action) or m.a.choice != 0 {
            m
        } else {
            staged = { ..m, a: { ..m.a, choice: action }, note: "", note_code: 0 }
            if staged.b.choice == 0 { staged } else { resolve(staged, staged.a.choice, staged.b.choice) }
        }
    } else {
        if !valid_choice(m.b, m.round, action) or m.b.choice != 0 {
            m
        } else {
            staged = { ..m, b: { ..m.b, choice: action }, note: "", note_code: 0 }
            if staged.a.choice == 0 { staged } else { resolve(staged, staged.a.choice, staged.b.choice) }
        }
    }

# Solo arcade mode: keys 1/2/3 pick P1's move and the CPU sled answers
# at once. The CPU boosts in turns when it has heat and drafts while
# trailing to earn heat. Heat 2 adds a tied setup draft, corner
# drafting, and a straight boost to steal a photo finish; heat 3 also
# boosts on straights to close a gap. A retry/reset attempt eases the
# CPU one tier (a heat-1 retry CPU never boosts at all), so a loss
# re-deals a kinder variant instead of escalating or replaying the
# identical heat; the attempt counter prices that ease. Both choices
# enter the tape, so snapshots and replays are unchanged.
cpu_choice : Model -> U8
cpu_choice = |m| {
    cpu_level = if m.attempt > 0 { if m.level > 1 { m.level - 1 } else { 0 } } else { m.level }
    if cpu_level >= 1 and turn_round(m.round) and m.b.heat >= 2 { boost }
    else if cpu_level >= 2 and m.b.heat >= 2 and m.b.distance + 2 >= finish_for(m.level) and m.b.distance + 1 < finish_for(m.level) { boost }
    else if cpu_level >= 3 and m.b.heat >= 2 and m.a.distance >= m.b.distance + 2 { boost }
    else if cpu_level >= 2 and !turn_round(m.round) and m.b.distance == m.a.distance and m.b.distance + 4 < finish_for(m.level) { draft }
    else if m.b.distance < m.a.distance { draft }
    else if cpu_level >= 2 and turn_round(m.round) and m.b.distance == m.a.distance { draft }
    else { coast }
}

solo : Model, U8 -> Model
solo = |m, action|
    if m.outcome != 0 or m.a.choice != 0 or m.b.choice != 0 or !valid_choice(m.a, m.round, action) {
        m
    } else {
        resolve(m, action, cpu_choice(m))
    }

# Campaign flow, only from a finished heat (next mid-heat is an ERROR,
# not a free bail-out): winning banks P1's heat score minus the attempt
# price and advances to a harder heat (winning heat 3 starts a fresh
# campaign, hint debt kept); losing, tying, or quitting retries the
# same heat with the banked score kept, the attempt counter raised, and
# the CPU eased one tier, so a failed heat cannot be farmed for points
# and a retry is never the identical heat for free.
advance : Model -> Model
advance = |m|
    if m.outcome == 1 and m.level >= 3 {
        heat_start(1, 0, m.hint_debt, 0)
    } else if m.outcome == 1 {
        heat_start(m.level + 1, m.banked + bank_gain(m), m.hint_debt, 0)
    } else {
        heat_start(m.level, m.banked, m.hint_debt, cap_u64(m.attempt + 1, attempt_cap))
    }

# Reset wipes the campaign (level and banked score) but never the
# priced state: hint debt survives and the attempt counter rises, so
# the fresh campaign races an eased CPU at a docked score/grade.
reset_game : Model -> Model
reset_game = |m|
    if !reset_live(m) {
        err(m, 9)
    } else {
        heat_start(1, 0, m.hint_debt, cap_u64(m.attempt + 1, attempt_cap))
    }

# Quit forfeits the heat to P2/CPU at grade F; next retries it at a
# raised attempt, reset starts over at a raised attempt. Quitting a
# finished heat is an ERROR.
quit_game : Model -> Model
quit_game = |m|
    if m.outcome != 0 {
        err(m, 3)
    } else {
        { ..m, outcome: 2, forfeited: Bool.True, note: "", note_code: 0 }
    }

# The hint names a strong move from the current positions. It is
# capped per heat (fewer in later heats) and each use adds 1 priced
# debt, capped, that survives reset/quit/next/restore and docks the
# effective score and grade, so hint-farming cannot play for free.
hint_advice : Model -> Str
hint_advice = |m| {
    finish = finish_for(m.level)
    boost_move = if turn_round(m.round) { 3 } else { 2 }
    remaining = if m.a.distance < finish { finish - m.a.distance } else { 0 }
    if m.a.heat >= 2 and m.a.distance + boost_move >= finish {
        "boost - it crosses the finish line"
    } else if m.a.heat >= 2 and turn_round(m.round) {
        "boost - the turn pays +3m for 2 heat"
    } else if m.a.distance < m.b.distance {
        "draft - trailing earns +1 heat in the slipstream"
    } else if m.a.distance == m.b.distance and turn_round(m.round) {
        "draft - cornering tied earns +1 heat"
    } else if m.a.distance > m.b.distance and m.a.heat >= 1 and !(m.a.heat == 2 and m.round % 4 == 2) {
        "draft - leading surges +2m for 1 heat"
    } else if m.a.distance == m.b.distance and remaining > 2 {
        "draft - tuck in and stall, then earn heat from behind"
    } else if m.a.distance > m.b.distance and m.a.heat == 2 and m.round % 4 == 2 {
        "coast - keep 2 heat for next round's turn boost"
    } else {
        "coast - steady +1m; draft only pays from behind or with heat to burn"
    }
}

hint_text : Model -> Str
hint_text = |m| "Hint: ${hint_advice(m)} (hint ${m.hints_used.to_str()}/${hint_allowance(m.level).to_str()}, debt ${m.hint_debt.to_str()}/${debt_cap.to_str()}; debt docks score/grade and survives reset, quit, next, and restore)"

give_hint : Model -> Model
give_hint = |m|
    if m.outcome != 0 or m.a.choice != 0 or m.b.choice != 0 or hints_left(m) == 0 {
        err(m, 8)
    } else {
        with_hint = { ..m, hints_used: m.hints_used + 1, hint_debt: cap_u64(m.hint_debt + 1, debt_cap), note_code: 1 }
        { ..with_hint, note: hint_text(with_hint) }
    }

# Notes are coded so a snapshot can restore the exact hint/ERROR text
# from one digit (the hint text is re-derived from the restored state).
note_text : U64, Model -> Str
note_text = |code, m|
    if code == 1 {
        hint_text(m)
    } else if code == 2 {
        "ERROR: not understood - use coast, draft, boost, hint, quit, next, or reset (hotseat a/s/d, j/k/l)."
    } else if code == 3 {
        "ERROR: heat is over - press next or reset."
    } else if code == 4 {
        "ERROR: a hotseat choice is locked in - the other rider must move (a/s/d or j/k/l)."
    } else if code == 5 {
        "ERROR: boost locked - need 2 heat."
    } else if code == 6 {
        "ERROR: that rider's choice is already locked in."
    } else if code == 7 {
        "ERROR: heat still running - finish it, or quit to forfeit."
    } else if code == 8 {
        "ERROR: hint unavailable now (heat over, choice locked, or hints used up this heat)."
    } else if code == 9 {
        "ERROR: nothing to reset - this heat is already fresh."
    } else {
        ""
    }

# A loud ERROR: zero game-state change, only the note (and its code).
err : Model, U64 -> Model
err = |m, code| { ..m, note: note_text(code, m), note_code: code }

solo_move : Model, U8 -> Model
solo_move = |m, action|
    if m.outcome != 0 {
        err(m, 3)
    } else if m.a.choice != 0 or m.b.choice != 0 {
        err(m, 4)
    } else if !valid_choice(m.a, m.round, action) {
        err(m, 5)
    } else {
        solo(m, action)
    }

choose_move : Model, Bool, U8 -> Model
choose_move = |m, is_a, action| {
    rider = if is_a { m.a } else { m.b }
    if m.outcome != 0 {
        err(m, 3)
    } else if rider.choice != 0 {
        err(m, 6)
    } else if !valid_choice(rider, m.round, action) {
        err(m, 5)
    } else {
        choose(m, is_a, action)
    }
}

# Commands match case-insensitively with extra spacing collapsed, and
# every Buttons-row label also fires bracketed exactly as shown, so the
# default-controls deck, text box, and terminal all drive the same
# tokens. This game subscribes to no tick (wants is "{}"), but a host
# "tick" token is preserved as a silent no-op rather than junk.
lower_byte : U8 -> U8
lower_byte = |byte| if byte >= 65 and byte <= 90 { byte + 32 } else { byte }

normalize : Str -> Str
normalize = |event| {
    lowered = bytes_to_str(List.map(Str.to_utf8(event), lower_byte), event)
    Str.join_with(List.fold(Str.split_on(lowered, " "), [], |acc, word| if word == "" { acc } else { List.append(acc, word) }), " ")
}

update : Model, U64, Str -> Model
update = |m, _player, event| {
    cmd = normalize(event)
    if cmd == "tick" {
        m
    } else if cmd == "reset" or cmd == "[reset]" {
        { ..reset_game(m), difficulty: m.difficulty }
    } else if cmd == "next" or cmd == "[next]" or cmd == "rematch" or cmd == "[rematch]" or cmd == "retry" or cmd == "restart" {
        if m.outcome == 0 { err(m, 7) } else { { ..advance(m), difficulty: m.difficulty } }
    } else if cmd == "hint" or cmd == "[hint]" {
        give_hint(m)
    } else if cmd == "quit" or cmd == "[quit]" or cmd == "forfeit" or cmd == "resign" {
        quit_game(m)
    } else if cmd == "1" or cmd == "[1]" or cmd == "coast" or cmd == "[coast]" {
        solo_move(m, coast)
    } else if cmd == "2" or cmd == "[2]" or cmd == "draft" or cmd == "[draft]" {
        solo_move(m, draft)
    } else if cmd == "3" or cmd == "[3]" or cmd == "boost" or cmd == "[boost]" {
        solo_move(m, boost)
    } else if cmd == "4" or cmd == "[4]" or cmd == "carve" or cmd == "[carve]" {
        solo_move(m, carve)
    } else if Str.starts_with(cmd, "difficulty ") {
        raw_d = Str.drop_prefix(cmd, "difficulty ")
        match Cohort.parse_difficulty(raw_d) {
            Ok(d) => { ..m, difficulty: d, note: "Difficulty: ${d}", note_code: 0 }
            Err(_) => err(m, 2)
        }
    } else if cmd == "p1 coast" or cmd == "a" {
        choose_move(m, Bool.True, coast)
    } else if cmd == "p1 draft" or cmd == "s" {
        choose_move(m, Bool.True, draft)
    } else if cmd == "p1 boost" or cmd == "d" {
        choose_move(m, Bool.True, boost)
    } else if cmd == "p1 carve" {
        choose_move(m, Bool.True, carve)
    } else if cmd == "p2 coast" or cmd == "j" {
        choose_move(m, Bool.False, coast)
    } else if cmd == "p2 draft" or cmd == "k" {
        choose_move(m, Bool.False, draft)
    } else if cmd == "p2 boost" or cmd == "l" {
        choose_move(m, Bool.False, boost)
    } else if cmd == "p2 carve" {
        choose_move(m, Bool.False, carve)
    } else {
        err(m, 2)
    }
}

winner : Model -> Str
winner = |m|
    if m.outcome == 1 { "P1" }
    else if m.outcome == 2 { "P2" }
    else if m.outcome == 3 { "tie" }
    else { "in_progress" }

track_line : Rider, U64 -> Str
track_line = |rider, finish| {
    remaining = if rider.distance < finish { finish - rider.distance } else { 0 }
    Str.concat(Str.concat(Str.concat(Str.repeat("-", rider.distance), ">"), Str.repeat(" ", remaining)), "|")
}

heat_pips : Rider -> Str
heat_pips = |rider| Str.concat(Str.repeat("*", rider.heat), Str.repeat("-", 3 - rider.heat))

# The furthest a rider can move next round: boost if charged, else a
# leading surge, else a plain coast/draft metre.
max_move : Rider, Rider, U64 -> U64
max_move = |rider, opponent, round| {
    boost_move = if rider.heat >= 2 { if turn_round(round) { 3 } else { 2 } } else { 0 }
    surge_move = if rider.distance > opponent.distance and rider.heat >= 1 { 2 } else { 1 }
    if boost_move > surge_move { boost_move } else { surge_move }
}

danger_line : Model -> Str
danger_line = |m| {
    finish = finish_for(m.level)
    a_can_finish = m.a.distance + max_move(m.a, m.b, m.round) >= finish
    b_can_finish = m.b.distance + max_move(m.b, m.a, m.round) >= finish
    b_remaining = if m.b.distance < finish { finish - m.b.distance } else { 0 }
    if m.outcome != 0 {
        "DANGER: none (heat over)"
    } else if b_can_finish and a_can_finish {
        "DANGER: both riders can finish next round - a shared crossing ties the heat"
    } else if b_can_finish {
        "DANGER: P2/CPU can finish next round and P1 cannot - this heat is about to be lost"
    } else if m.b.distance > m.a.distance {
        "DANGER: P2/CPU leads and needs ${b_remaining.to_str()}m - draft from behind to earn heat"
    } else {
        "DANGER: none - P2/CPU needs ${b_remaining.to_str()}m"
    }
}

# State-aware Buttons row: every label is exactly a lowercase command
# token that fires in this state, and dead controls (locked boost,
# spent hints, next mid-heat, quit/reset when inapplicable, solo moves
# while a hotseat choice is locked or the heat is over) are omitted.
buttons_line : Model -> Str
buttons_line = |m|
    if m.outcome != 0 {
        "Buttons: [next] [reset]"
    } else if m.a.choice != 0 or m.b.choice != 0 {
        "Buttons: [quit] [reset]"
    } else {
        boost_button = if m.a.heat >= 2 { " [boost]" } else { "" }
        hint_button = if hints_left(m) > 0 { " [hint]" } else { "" }
        reset_button = if reset_live(m) { " [reset]" } else { "" }
        "Buttons: [coast] [draft]${boost_button}${hint_button} [quit]${reset_button}"
    }

view : Model -> Str
view = |m| {
    finish = finish_for(m.level)
    is_turn = turn_round(m.round)
    section = if is_turn {
        "TURN: Boost +3m for 2 heat; tied/trailing Draft corners +1m and +1 heat"
    } else {
        turn_in = 3 - (m.round % 4)
        "STRAIGHT: turn in ${turn_in.to_str()} round(s); Boost +2m now or save it for +3m in the turn"
    }
    draft_hint = if m.a.distance < m.b.distance {
        "Draft trailing: +1m and +1 heat"
    } else if m.a.distance == m.b.distance and is_turn {
        "Draft tied in the turn: +1m and +1 heat"
    } else if m.a.distance == m.b.distance {
        "Draft tied: tuck in and stall 0m to fall behind, then earn heat"
    } else if m.a.heat >= 1 {
        "Draft leading: surge +2m for 1 heat"
    } else {
        "Draft leading: no slipstream ahead, same as Coast until you hold heat"
    }
    boost_hint = if m.a.heat >= 2 and is_turn {
        "Boost READY: +3m for 2 heat"
    } else if m.a.heat >= 2 {
        "Boost READY: +2m for 2 heat on this straight"
    } else {
        "Boost locked: need 2 heat, you have ${m.a.heat.to_str()}"
    }
    a_choice = if m.a.choice == 0 { "waiting" } else { "ready" }
    b_choice = if m.b.choice == 0 { "waiting" } else { "ready" }
    lead = if m.a.distance > m.b.distance { "P1 leads" } else if m.b.distance > m.a.distance { "P2 leads" } else { "Dead heat" }
    next_level = (m.level + 1).to_str()
    status = if m.forfeited {
        "Quit: P1 forfeits heat ${m.level.to_str()}. Press next to retry the heat (attempt +1, CPU eased, banked score kept), or reset."
    } else if m.outcome == 1 and m.level >= 3 {
        "CHAMPION! P1 wins heat 3 and the campaign. Press next for a new campaign (hint debt kept), or reset."
    } else if m.outcome == 1 {
        "P1 wins heat ${m.level.to_str()}! Press next to bank ${bank_gain(m).to_str()} pts and race heat ${next_level}, or reset."
    } else if m.outcome == 2 {
        "P2 wins heat ${m.level.to_str()}. Press next to retry the heat (banked score kept, attempt +1, CPU eased), or reset."
    } else if m.outcome == 3 {
        "Photo finish: tie in heat ${m.level.to_str()}. Press next to retry the heat (attempt +1, CPU eased), or reset."
    } else if m.a.choice != 0 or m.b.choice != 0 {
        "Choice locked in: waiting for the other rider. Solo buttons need a fresh round."
    } else {
        "Choose: solo buttons resolve at once vs the CPU; hotseat waits for both riders."
    }
    grade_line = if m.outcome == 0 {
        "GRADE: projected ${grade_label(m)} (debt ${m.hint_debt.to_str()}, attempt ${m.attempt.to_str()}; loss or quit is F)"
    } else {
        "GRADE: ${grade_label(m)} (debt ${m.hint_debt.to_str()}, attempt ${m.attempt.to_str()})"
    }
    note_line = if m.note == "" { "" } else { "\n${m.note}" }
    "SLIPSTREAM SLEDS  HEAT ${m.level.to_str()}/3  ROUND ${m.round.to_str()}  ${lead}  FINISH ${finish.to_str()}m  BANKED ${m.banked.to_str()} pts\nGOAL: First to ${finish.to_str()}m wins the heat. Win all 3 heats to become champion; lose, tie, or quit and retry the heat against an eased CPU at a priced attempt.\n${danger_line(m)}\nSCORE: P1 ${m.score_a.to_str()} (banked ${m.banked.to_str()}, effective ${effective_score(m).to_str()} after debt/attempt docks) vs P2/CPU ${m.score_b.to_str()}  HINTS ${hints_left(m).to_str()} left, debt ${m.hint_debt.to_str()}/${debt_cap.to_str()}  ATTEMPT ${m.attempt.to_str()}\n${grade_line}\nP1     ${m.a.distance.to_str()} m   HEAT ${m.a.heat.to_str()} ${heat_pips(m.a)}   SCORE ${m.score_a.to_str()}   ${a_choice}\n${track_line(m.a, finish)}\nP2/CPU ${m.b.distance.to_str()} m   HEAT ${m.b.heat.to_str()} ${heat_pips(m.b)}   SCORE ${m.score_b.to_str()}   ${b_choice}\n${track_line(m.b, finish)}\n${section}\n${draft_hint}. ${boost_hint}.\n${buttons_line(m)}\nText: coast/draft/boost solo vs CPU; hint/quit/next/reset when shown; hotseat P1 a/s/d, P2 j/k/l (or p1 coast .. p2 boost)\n${status}${note_line}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |m| {
    outcome = winner(m)
    forfeited_json = if m.forfeited { "true" } else { "false" }
    "{\"level\":${m.level.to_str()},\"round\":${m.round.to_str()},\"finish\":${finish_for(m.level).to_str()},\"distance_p1\":${m.a.distance.to_str()},\"distance_p2\":${m.b.distance.to_str()},\"score_p1\":${m.score_a.to_str()},\"score_p2\":${m.score_b.to_str()},\"banked\":${m.banked.to_str()},\"effective_score\":${effective_score(m).to_str()},\"hints_used\":${m.hints_used.to_str()},\"hints_left\":${hints_left(m).to_str()},\"hint_debt\":${m.hint_debt.to_str()},\"attempt\":${m.attempt.to_str()},\"forfeited\":${forfeited_json},\"grade\":\"${grade_label(m)}\",\"app_result\":{\"app_id\":\"slipstream-sleds\",\"result_kind\":\"match\",\"players\":[\"P1\",\"P2\"],\"outcome\":\"${outcome}\",\"summary\":\"${outcome} in heat ${m.level.to_str()} at round ${m.round.to_str()}, score ${m.score_a.to_str()}-${m.score_b.to_str()}\"}}"
}

encode_choice : U8 -> U8
encode_choice = |action| 48 + action

decode_choice : U8 -> U8
decode_choice = |byte| if byte >= 48 and byte <= 51 { byte - 48 } else { 255 }

digit_byte : U64 -> U8
digit_byte = |value|
    if value % 10 == 0 { 48 }
    else if value % 10 == 1 { 49 }
    else if value % 10 == 2 { 50 }
    else if value % 10 == 3 { 51 }
    else if value % 10 == 4 { 52 }
    else if value % 10 == 5 { 53 }
    else if value % 10 == 6 { 54 }
    else if value % 10 == 7 { 55 }
    else if value % 10 == 8 { 56 }
    else { 57 }

digit_value : U8 -> U64
digit_value = |byte|
    if byte == 49 { 1 }
    else if byte == 50 { 2 }
    else if byte == 51 { 3 }
    else if byte == 52 { 4 }
    else if byte == 53 { 5 }
    else if byte == 54 { 6 }
    else if byte == 55 { 7 }
    else if byte == 56 { 8 }
    else if byte == 57 { 9 }
    else { 0 }

# S2 snapshots: "S2" + heat digit + six banked-score digits + two
# pending-choice digits + two choice digits per resolved round. Scores
# are re-derived by replaying the tape; only the heat and the banked
# campaign score need header space. S3 is additive: the same header
# plus five priced-state digits (hint debt, hints used, attempt,
# forfeit flag, note code), emitted only when any of them is nonzero,
# so a fresh or debt-free snapshot stays byte-identical to S2. Legacy
# S1 snapshots (heat 1, no banked score) still restore below.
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
    banked_digits = [digit_byte(m.banked / 100000), digit_byte(m.banked / 10000), digit_byte(m.banked / 1000), digit_byte(m.banked / 100), digit_byte(m.banked / 10), digit_byte(m.banked)]
    encoded_tape = List.map(m.tape, encode_choice)
    if m.hint_debt == 0 and m.hints_used == 0 and m.attempt == 0 and !m.forfeited and m.note_code == 0 {
        header = List.concat(List.concat([83, 50, 48 + m.level], banked_digits), [encode_choice(m.a.choice), encode_choice(m.b.choice)])
        bytes_to_str(List.concat(header, encoded_tape), "S2100000000")
    } else {
        forfeit_digit = if m.forfeited { 49 } else { 48 }
        header = List.concat(List.concat([83, 51, 48 + m.level], banked_digits), [encode_choice(m.a.choice), encode_choice(m.b.choice), digit_byte(m.hint_debt), digit_byte(m.hints_used), digit_byte(m.attempt), forfeit_digit, digit_byte(m.note_code)])
        bytes_to_str(List.concat(header, encoded_tape), "S2100000000")
    }
}

legacy_snapshot : Model -> Str
legacy_snapshot = |m| {
    pending = [83, 49, encode_choice(m.a.choice), encode_choice(m.b.choice)]
    encoded_tape = List.map(m.tape, encode_choice)
    bytes_to_str(List.concat(pending, encoded_tape), "S100")
}

replay : Model, List(U8), U64 -> Model
replay = |m, tape, index|
    if index + 1 >= List.len(tape) {
        m
    } else {
        action_a = RocText.byte_at(tape, index)
        action_b = RocText.byte_at(tape, index + 1)
        next = resolve(m, action_a, action_b)
        if List.len(next.tape) == List.len(m.tape) { m } else { replay(next, tape, index + 2) }
    }

# Every header value arrives as a single bounded digit (digit_value
# maps any byte to 0-9, decode_choice to 0-3 or 255), and the priced
# fields are range-checked here before any arithmetic uses them; the
# canonical re-encode then rejects non-digit bytes, forged hint counts
# over the heat's allowance, debt below the hints it must have paid
# for, a hint note with no hint spent, and a forfeit pasted onto a
# tape that already finished the heat.
restore_from : U8, U8, U64, U8, U8, U64, U64, U64, Bool, U64, List(U8), Str -> Model
restore_from = |version, level, banked, pending_a, pending_b, debt, hints, attempt, forfeited, note_code, tape, text| {
    start = { ..heat_start(level, banked, debt, attempt), hints_used: hints }
    base = replay(start, tape, 0)
    pending =
        if base.outcome != 0 or (pending_a != 0 and !valid_choice(base.a, base.round, pending_a)) or (pending_b != 0 and !valid_choice(base.b, base.round, pending_b)) {
            base
        } else {
            { ..base, a: { ..base.a, choice: pending_a }, b: { ..base.b, choice: pending_b } }
        }
    settled = if forfeited and base.outcome == 0 { { ..pending, outcome: 2, forfeited: Bool.True } } else { pending }
    restored = { ..settled, note: note_text(note_code, settled), note_code: note_code }
    extras_valid = debt <= debt_cap and attempt <= attempt_cap and note_code <= 9 and hints <= hint_allowance(level) and (debt >= hints or debt == debt_cap) and (note_code != 1 or (hints > 0 and restored.outcome == 0 and pending_a == 0 and pending_b == 0)) and (!forfeited or base.outcome == 0)
    canonical = if version == 1 { legacy_snapshot(restored) == text } else { snapshot(restored) == text }
    if extras_valid and (pending_a == 0 or pending_b == 0) and canonical and List.len(base.tape) == List.len(tape) { restored } else { init(0) }
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n >= 4 and n <= 100 and n % 2 == 0 and RocText.byte_at(bytes, 0) == 83 and RocText.byte_at(bytes, 1) == 49 {
        tape = List.map(List.drop_first(bytes, 4), decode_choice)
        restore_from(1, 1, 0, decode_choice(RocText.byte_at(bytes, 2)), decode_choice(RocText.byte_at(bytes, 3)), 0, 0, 0, Bool.False, 0, tape, text)
    } else if n >= 11 and n <= 220 and (n - 11) % 2 == 0 and RocText.byte_at(bytes, 0) == 83 and RocText.byte_at(bytes, 1) == 50 and RocText.byte_at(bytes, 2) >= 49 and RocText.byte_at(bytes, 2) <= 51 {
        banked = digit_value(RocText.byte_at(bytes, 3)) * 100000 + digit_value(RocText.byte_at(bytes, 4)) * 10000 + digit_value(RocText.byte_at(bytes, 5)) * 1000 + digit_value(RocText.byte_at(bytes, 6)) * 100 + digit_value(RocText.byte_at(bytes, 7)) * 10 + digit_value(RocText.byte_at(bytes, 8))
        tape = List.map(List.drop_first(bytes, 11), decode_choice)
        restore_from(2, RocText.byte_at(bytes, 2) - 48, banked, decode_choice(RocText.byte_at(bytes, 9)), decode_choice(RocText.byte_at(bytes, 10)), 0, 0, 0, Bool.False, 0, tape, text)
    } else if n >= 16 and n <= 220 and (n - 16) % 2 == 0 and RocText.byte_at(bytes, 0) == 83 and RocText.byte_at(bytes, 1) == 51 and RocText.byte_at(bytes, 2) >= 49 and RocText.byte_at(bytes, 2) <= 51 {
        banked = digit_value(RocText.byte_at(bytes, 3)) * 100000 + digit_value(RocText.byte_at(bytes, 4)) * 10000 + digit_value(RocText.byte_at(bytes, 5)) * 1000 + digit_value(RocText.byte_at(bytes, 6)) * 100 + digit_value(RocText.byte_at(bytes, 7)) * 10 + digit_value(RocText.byte_at(bytes, 8))
        tape = List.map(List.drop_first(bytes, 16), decode_choice)
        restore_from(3, RocText.byte_at(bytes, 2) - 48, banked, decode_choice(RocText.byte_at(bytes, 9)), decode_choice(RocText.byte_at(bytes, 10)), digit_value(RocText.byte_at(bytes, 11)), digit_value(RocText.byte_at(bytes, 12)), digit_value(RocText.byte_at(bytes, 13)), RocText.byte_at(bytes, 14) == 49, digit_value(RocText.byte_at(bytes, 15)), tape, text)
    } else {
        init(0)
    }
}

bytes_to_str : List(U8), Str -> Str
bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) {
    Ok(value) => value
    Err(_) => fallback
}

run : List(Str) -> Model
run = |events| List.fold(events, init(0), |m, event| update(m, 1, event))

run_from : Model, List(Str) -> Model
run_from = |state, events| List.fold(events, state, |m, event| update(m, 1, event))

# The oracle checks both arrivals against the same pre-round state.
expect run(["p1 coast"]).round == 0 and run(["p1 coast"]).a.choice == coast
expect run(["p1 coast", "p2 draft"]) == run(["p2 draft", "p1 coast"])
expect run(["p1 coast", "p2 draft"]).b.heat == 0
expect run(["p1 draft", "p2 coast"]).a.heat == 0

# P2 trails by one space on each straight, earns heat by drafting, then
# spends two heat at round four to pass P1 without sharing a cell.
overtake : Model
overtake = run_from({ ..init(0), a: { distance: 4, heat: 0, choice: 0 }, b: { distance: 3, heat: 0, choice: 0 } }, [
    "p1 coast", "p2 draft",
    "p1 coast", "p2 draft",
    "p1 coast", "p2 draft",
    "p1 coast", "p2 boost",
])
expect overtake.round == 4 and overtake.a.distance == 8 and overtake.b.distance == 9
expect overtake.b.distance > overtake.a.distance and overtake.b.heat == 1

# Starting from the real opening state, an early draft must create a gap so
# the trailer can earn heat and reach the same turn overtake as the example.
reachable_overtake : Model
reachable_overtake = run([
    "p1 coast", "p2 draft",
    "p1 coast", "p2 draft",
    "p1 coast", "p2 draft",
    "p1 coast", "p2 boost",
])
expect reachable_overtake.round == 4 and reachable_overtake.a.distance == 4 and reachable_overtake.b.distance == 5
expect reachable_overtake.b.distance > reachable_overtake.a.distance and reachable_overtake.b.heat == 0

finish_tie : Model
finish_tie = resolve({ ..init(0), round: 11, a: { distance: 11, heat: 0, choice: 0 }, b: { distance: 11, heat: 0, choice: 0 } }, coast, coast)
expect finish_tie.outcome == 3 and winner(finish_tie) == "tie"
expect update(finish_tie, 1, "reset").attempt == 1 and update(finish_tie, 1, "reset").round == 0 and update(finish_tie, 1, "reset").level == 1
expect Str.contains(update(finish_tie, 1, "p1 coast").note, "ERROR: heat is over") and { ..update(finish_tie, 1, "p1 coast"), note: "", note_code: 0 } == finish_tie
replay_sample : Model
replay_sample = run(["p1 coast", "p2 coast", "p1 draft", "p2 coast"])
expect restore(snapshot(replay_sample)) == replay_sample
pending_sample : Model
pending_sample = run(["p1 coast"])
expect restore(snapshot(pending_sample)) == pending_sample
expect restore("S111") == init(0)
expect restore("invalid") == init(0)
expect snapshot(init(0)) == "S2100000000"
expect restore("S100") == init(0)
expect restore("S110") == pending_sample

# Both riders may tuck in on every straight; turn movement still ends the
# slowest legal race at round 48. Every reachable journal must roundtrip.
slow_race : U64 -> Model
slow_race = |rounds| List.fold(List.repeat("", rounds), init(0), |m, _| update(update(m, 1, "p1 draft"), 2, "p2 draft"))
expect restore(snapshot(slow_race(13))) == slow_race(13)
expect slow_race(48).outcome == 3 and slow_race(48).round == 48
expect restore(snapshot(slow_race(48))) == slow_race(48)

# The longest heat-3 journal (both riders drafting for 80 rounds) still
# fits the snapshot bound and roundtrips.
slow_heat3 : Model
slow_heat3 = List.fold(List.repeat("", 80), fresh_heat(3, 515), |m, _| update(update(m, 1, "p1 draft"), 2, "p2 draft"))
expect slow_heat3.outcome == 3 and slow_heat3.round == 80
expect restore(snapshot(slow_heat3)) == slow_heat3

# Solo CPU oracles: one key resolves a full round, the CPU drafts while
# trailing to earn heat and boosts in the turn, and a solo race replays.
solo_race : Model
solo_race = run(["1", "1", "1", "1"])
expect solo_race.round == 4 and solo_race.a.distance == 4 and solo_race.b.distance == 4
expect restore(snapshot(solo_race)) == solo_race
expect run(["2"]).round == 1 and run(["2"]).a.distance == 0 and run(["2"]).b.distance == 1
expect solo({ ..init(0), a: { distance: 2, heat: 0, choice: 0 }, b: { distance: 1, heat: 0, choice: 0 } }, coast).b.heat == 1
expect solo({ ..init(0), round: 3, a: { distance: 3, heat: 0, choice: 0 }, b: { distance: 3, heat: 2, choice: 0 } }, coast).b.distance == 6
expect Str.contains(view(solo_race), "Buttons:") and Str.contains(view(solo_race), "Dead heat")

# No dead controls: boost fires on a straight for +2, a leading draft
# surges +2 for 1 heat, a tied turn draft corners for heat, and a
# locked boost is explained in the view instead of silently failing.
straight_boost : Model
straight_boost = solo({ ..init(0), a: { distance: 5, heat: 2, choice: 0 }, b: { distance: 5, heat: 0, choice: 0 } }, boost)
expect straight_boost.a.distance == 7 and straight_boost.a.heat == 0 and straight_boost.score_a == 15
surge : Model
surge = solo({ ..init(0), a: { distance: 6, heat: 1, choice: 0 }, b: { distance: 5, heat: 0, choice: 0 } }, draft)
expect surge.a.distance == 8 and surge.a.heat == 0 and surge.score_a == 15
corner_draft : Model
corner_draft = resolve({ ..init(0), round: 3, a: { distance: 3, heat: 0, choice: 0 }, b: { distance: 3, heat: 0, choice: 0 } }, draft, draft)
expect corner_draft.a.distance == 4 and corner_draft.a.heat == 1 and corner_draft.b.heat == 1
expect Str.contains(run(["3"]).note, "ERROR: boost locked") and { ..run(["3"]), note: "", note_code: 0 } == init(0) and Str.contains(view(init(0)), "Boost locked")
expect Str.contains(view(init(0)), "Buttons: [coast] [draft] [hint] [quit]") and !Str.contains(view(init(0)), "[boost]") and !Str.contains(view(init(0)), "[next]") and !Str.contains(view(init(0)), "[reset]")
expect run(["coast"]) == run(["1"]) and run(["draft"]) == run(["2"]) and run(["boost"]) == run(["3"])

# A full solo heat played to a win: coast the first turn, tuck in and
# draft for heat, boost through the second turn, and hold the lead home.
solo_win : Model
solo_win = run(["1", "1", "1", "1", "2", "2", "2", "3", "1", "1", "1"])
expect solo_win.outcome == 1 and solo_win.round == 11 and solo_win.a.distance == 12 and solo_win.b.distance == 11
expect solo_win.score_a == 245 and solo_win.score_b == 30
expect Str.contains(view(solo_win), "P1 wins heat 1")
expect Str.contains(records(solo_win), "\"level\":1") and Str.contains(records(solo_win), "\"score_p1\":245")

# The greedy early draft loses the same heat: the CPU re-drafts behind
# P1, boosts past in the second turn, and crosses first. Retrying keeps
# the banked score and restarts heat 1; rematch is the same door.
solo_lose : Model
solo_lose = run(["2", "2", "2", "3", "1", "1", "1", "1", "2", "2"])
expect solo_lose.outcome == 2 and solo_lose.round == 10 and solo_lose.a.distance == 11 and solo_lose.b.distance == 12
expect solo_lose.score_b == 260
expect update(solo_lose, 1, "next").attempt == 1 and update(solo_lose, 1, "next").level == 1 and update(solo_lose, 1, "next").banked == 0 and update(solo_lose, 1, "next").round == 0
expect update(solo_lose, 1, "rematch") == update(solo_lose, 1, "next")
expect Str.contains(view(solo_lose), "retry the heat")

# Coasting every round photo-finishes; a tie also retries the heat.
solo_tie : Model
solo_tie = run(["1", "1", "1", "1", "1", "1", "1", "1", "1", "1", "1", "1"])
expect solo_tie.outcome == 3 and solo_tie.round == 12 and update(solo_tie, 1, "next").attempt == 1 and update(solo_tie, 1, "next").round == 0

# Campaign escalation: the heat-2 CPU setup-drafts from a tie and
# straight-boosts to steal a photo finish that heat 1 concedes.
expect solo(fresh_heat(2, 0), coast).b.distance == 0
expect solo(init(0), coast).b.distance == 1
photo_steal : Model
photo_steal = solo({ ..fresh_heat(2, 0), a: { distance: 15, heat: 0, choice: 0 }, b: { distance: 14, heat: 2, choice: 0 } }, coast)
expect photo_steal.outcome == 3 and photo_steal.b.distance == 16
expect solo({ ..init(0), a: { distance: 11, heat: 0, choice: 0 }, b: { distance: 10, heat: 2, choice: 0 } }, coast).outcome == 1

# The whole campaign to completion: win heat 1, bank 245 and advance;
# win the 16 m heat 2, bank 515 total; win the 20 m heat 3 and take
# the champion banner, then next starts a fresh campaign.
heat2_start : Model
heat2_start = update(solo_win, 1, "next")
expect heat2_start.level == 2 and heat2_start.banked == 245 and heat2_start.round == 0
expect restore(snapshot(heat2_start)) == heat2_start
heat2_win : Model
heat2_win = run_from(heat2_start, ["1", "1", "1", "1", "1", "1", "1", "1", "2", "2", "2", "3", "2"])
expect heat2_win.outcome == 1 and heat2_win.a.distance == 16 and heat2_win.score_a == 270
heat3_start : Model
heat3_start = update(heat2_win, 1, "next")
expect heat3_start.level == 3 and heat3_start.banked == 515
champion : Model
champion = run_from(heat3_start, ["1", "1", "1", "1", "1", "2", "2", "3", "1", "1", "1", "1", "1", "2", "2", "3"])
expect champion.outcome == 1 and champion.a.distance == 20 and champion.score_a == 310
expect Str.contains(view(champion), "CHAMPION")
expect update(champion, 1, "next") == init(0)
expect restore(snapshot(champion)) == champion
expect hints_left(heat2_start) == 2 and hints_left(heat3_start) == 1

# Junk and inapplicable input is a loud ERROR with zero game-state
# change (only the note differs); a host tick is a silent no-op.
junk_state : Model
junk_state = run(["1", "banana"])
expect Str.contains(junk_state.note, "ERROR: not understood") and { ..junk_state, note: "", note_code: 0 } == run(["1"])
expect Str.contains(run([""]).note, "ERROR:") and run([""]).round == 0
expect Str.contains(run(["next"]).note, "ERROR: heat still running") and run(["next"]).round == 0 and run(["next"]).attempt == 0
expect Str.contains(run(["reset"]).note, "ERROR: nothing to reset") and run(["reset"]).attempt == 0
expect run(["tick"]) == init(0) and run(["1", "tick"]) == run(["1"])
expect Str.contains(run(["1", "next"]).note, "ERROR:") and run(["1", "next"]).round == 1 and run(["1", "next"]).a.distance == 1
expect Str.contains(run(["p1 coast", "p1 draft"]).note, "ERROR: that rider's choice") and run(["p1 coast", "p1 draft"]).a.choice == coast and run(["p1 coast", "p1 draft"]).round == 0
expect Str.contains(run(["p2 boost"]).note, "ERROR: boost locked") and run(["p2 boost"]).b.choice == 0
expect Str.contains(run(["p1 coast", "coast"]).note, "ERROR: a hotseat choice is locked in") and run(["p1 coast", "coast"]).round == 0
expect restore(snapshot(junk_state)) == junk_state

# Buttons are verbatim live tokens in every key state, and bracketed
# or capitalised forms of a label fire the same command.
boost_ready : Model
boost_ready = run(["1", "1", "1", "1", "2", "2", "2"])
expect boost_ready.a.distance == 6 and boost_ready.a.heat == 2 and boost_ready.b.distance == 7 and boost_ready.round == 7
expect Str.contains(view(boost_ready), "Buttons: [coast] [draft] [boost] [hint] [quit] [reset]")
expect Str.contains(view(pending_sample), "Buttons: [quit] [reset]")
expect Str.contains(view(solo_win), "Buttons: [next] [reset]")
expect run(["[coast]"]) == run(["1"]) and run(["COAST"]) == run(["1"]) and run(["[hint]"]).hint_debt == 1

# Hints are priced: debt docks score/grade and survives reset, quit,
# next, and restore; the per-heat cap refuses further hints loudly.
hinted : Model
hinted = run(["hint"])
expect hinted.hints_used == 1 and hinted.hint_debt == 1 and hinted.round == 0 and Str.contains(hinted.note, "Hint: draft")
expect snapshot(hinted) == "S310000000011001" and restore(snapshot(hinted)) == hinted
expect Str.contains(records(hinted), "\"hint_debt\":1") and Str.contains(records(hinted), "\"grade\":\"A\"")
expect run(["hint", "hint", "hint", "hint"]).hints_used == 3 and run(["hint", "hint", "hint", "hint"]).hint_debt == 3 and Str.contains(run(["hint", "hint", "hint", "hint"]).note, "ERROR: hint unavailable")
expect Str.contains(view(run(["hint", "hint", "hint"])), "Buttons: [coast] [draft] [quit]\n")
expect run(["hint", "1", "reset"]).hint_debt == 1 and run(["hint", "1", "reset"]).attempt == 1 and run(["hint", "1", "reset"]).hints_used == 0 and run(["hint", "1", "reset"]).round == 0
expect run_from(fresh_heat(3, 0), ["hint", "hint"]).hints_used == 1 and run_from(fresh_heat(3, 0), ["hint", "hint"]).hint_debt == 1 and Str.contains(run_from(fresh_heat(3, 0), ["hint", "hint"]).note, "ERROR: hint unavailable")
hinted_win : Model
hinted_win = run_from(hinted, ["1", "1", "1", "1", "2", "2", "2", "3", "1", "1", "1"])
expect hinted_win.outcome == 1 and hinted_win.score_a == 245 and hinted_win.hint_debt == 1 and effective_score(hinted_win) == 235 and grade_label(hinted_win) == "A"
expect update(hinted_win, 1, "next").level == 2 and update(hinted_win, 1, "next").banked == 245 and update(hinted_win, 1, "next").hint_debt == 1 and update(hinted_win, 1, "next").hints_used == 0

# Quit forfeits at grade F, stands against further moves/quits, and
# its retry is a priced, eased attempt; debt survives the whole path.
quit_hinted : Model
quit_hinted = run(["hint", "quit"])
expect quit_hinted.outcome == 2 and quit_hinted.forfeited and grade_label(quit_hinted) == "F" and quit_hinted.hint_debt == 1
expect restore(snapshot(quit_hinted)) == quit_hinted
expect update(quit_hinted, 1, "next").attempt == 1 and update(quit_hinted, 1, "next").hint_debt == 1 and update(quit_hinted, 1, "next").level == 1
expect Str.contains(view(run(["1", "quit"])), "GRADE: F") and Str.contains(view(run(["1", "quit"])), "Buttons: [next] [reset]")
expect Str.contains(update(quit_hinted, 1, "quit").note, "ERROR: heat is over") and { ..update(quit_hinted, 1, "quit"), note: "", note_code: 0 } == quit_hinted
expect Str.contains(update(quit_hinted, 1, "coast").note, "ERROR: heat is over") and update(quit_hinted, 1, "coast").outcome == 2
expect restore(snapshot(run(["p1 coast", "quit"]))) == run(["p1 coast", "quit"])

# Reset/retry pricing: a reset raises the attempt (eased CPU, docked
# bank) and cannot be spammed at a fresh heat to shop for ease; a loss
# eases the CPU instead of escalating it.
expect run(["1", "reset"]).attempt == 1 and run(["1", "reset"]).round == 0 and run(["1", "reset", "reset"]).attempt == 1 and Str.contains(run(["1", "reset", "reset"]).note, "ERROR: nothing to reset")
expect update({ ..solo_win, attempt: 2 }, 1, "next").banked == 195 and update({ ..solo_win, attempt: 2 }, 1, "next").attempt == 0
expect solo({ ..init(0), attempt: 1, round: 3, a: { distance: 3, heat: 0, choice: 0 }, b: { distance: 3, heat: 2, choice: 0 } }, coast).b.distance == 4

# GOAL/DANGER/SCORE/GRADE lines, with grades for win, loss, and tie.
expect Str.contains(view(init(0)), "GOAL:") and Str.contains(view(init(0)), "DANGER: none") and Str.contains(view(init(0)), "SCORE:") and Str.contains(view(init(0)), "GRADE: projected S")
expect Str.contains(view({ ..init(0), a: { distance: 5, heat: 0, choice: 0 }, b: { distance: 11, heat: 0, choice: 0 } }), "DANGER: P2/CPU can finish next round")
expect grade_label(solo_win) == "S" and grade_label(solo_lose) == "F" and grade_label(solo_tie) == "D"

# Legacy snapshots still restore; forged S3 priced fields are rejected.
expect restore("S2100000000") == init(0)
expect restore("S310000000099001") == init(0)
expect restore("S310000000000001") == init(0)
expect restore("S390000000010000") == init(0)

# Oracle: Dynamic Cohort difficulty changes records() cohort fields and scales score faster on hard.
expect {
    m_norm = update(init(0), 0, "carve")
    m_hard = update(update(init(0), 0, "difficulty hard"), 0, "carve")
    m_easy = update(update(init(0), 0, "difficulty easy"), 0, "carve")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and effective_score(m_hard) > effective_score(m_norm)
        and effective_score(m_norm) > effective_score(m_easy)
}

# Oracle (R4.18): Ski/sled carving clears slope obstacles (+2m + heat) and cuts slipstream wake cleanly.
expect {
    # Round 2 is an obstacle round (round+1 == 3); carve clears it faster than coast.
    base_obs = { ..init(0), round: 2 }
    carved = move(base_obs.a, base_obs.b, 2, carve)
    coasted = move(base_obs.a, base_obs.b, 2, coast)
    # Trailing within 2m is in_slipstream_wake; carving out of wake surges +2m.
    trailer = { distance: 4, heat: 0, choice: 0 }
    leader = { distance: 6, heat: 0, choice: 0 }
    wake_carve = move(trailer, leader, 1, carve)
    slope_obstacle(2)
        and carved.distance == coasted.distance + 1
        and carved.heat == 1
        and in_slipstream_wake(trailer, leader)
        and wake_carve.distance == 6
}

# Oracle (Cohort additive snapshot): snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
