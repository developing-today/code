import lib.RocText
# Simultaneous two-rider heat race, played as a three-heat campaign.
# Track rounds 4, 8, 12, ... are turns; riders never occupy or block one
# another, so a boost may pass cleanly. Win a heat to advance to a longer
# track against a smarter CPU; lose or tie and the heat is retried.
Rider : { distance : U64, heat : U64, choice : U8 }
Model : { a : Rider, b : Rider, round : U64, outcome : U8, tape : List(U8), level : U8, score_a : U64, score_b : U64, banked : U64 }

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

# Heat 1 is the original 12 m track; heats 2 and 3 stretch the race.
finish_for : U8 -> U64
finish_for = |level| if level == 2 { 16 } else if level == 3 { 20 } else { 12 }

start_rider : Rider
start_rider = { distance: 0, heat: 0, choice: 0 }

fresh_heat : U8, U64 -> Model
fresh_heat = |level, banked| { a: start_rider, b: start_rider, round: 0, outcome: 0, tape: [], level: level, score_a: 0, score_b: 0, banked: banked }

init : U64 -> Model
init = |_seed| fresh_heat(1, 0)

turn_round : U64 -> Bool
turn_round = |round| (round + 1) % 4 == 0

# Boost is live on any round once a rider holds 2 heat: +3 in a turn,
# +2 on a straight, so saving it for the turn is a real decision instead
# of the button silently doing nothing three rounds out of four.
valid_choice : Rider, U64, U8 -> Bool
valid_choice = |rider, _round, action|
    action == coast or action == draft or (action == boost and rider.heat >= 2)

charge : U64 -> U64
charge = |heat| if heat < 3 { heat + 1 } else { 3 }

# One rider's move against the pre-round positions. Draft is never a
# dead copy of coast: trailing it earns heat, tied on a straight it
# tucks in and stalls to fall behind, tied in a turn it corners for
# heat, and leading it surges +2 by burning 1 heat.
move : Rider, Rider, U64, U8 -> Rider
move = |self, opponent, round, action|
    if action == boost {
        { distance: self.distance + (if turn_round(round) { 3 } else { 2 }), heat: self.heat - 2, choice: 0 }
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
            staged = { ..m, a: { ..m.a, choice: action } }
            if staged.b.choice == 0 { staged } else { resolve(staged, staged.a.choice, staged.b.choice) }
        }
    } else {
        if !valid_choice(m.b, m.round, action) or m.b.choice != 0 {
            m
        } else {
            staged = { ..m, b: { ..m.b, choice: action } }
            if staged.a.choice == 0 { staged } else { resolve(staged, staged.a.choice, staged.b.choice) }
        }
    }

# Solo arcade mode: keys 1/2/3 pick P1's move and the CPU sled answers
# at once. The CPU boosts in turns when it has heat and drafts while
# trailing to earn heat. Heat 2 adds a tied setup draft, corner
# drafting, and a straight boost to steal a photo finish; heat 3 also
# boosts on straights to close a gap. Both choices enter the tape, so
# snapshots and replays are unchanged.
cpu_choice : Model -> U8
cpu_choice = |m|
    if turn_round(m.round) and m.b.heat >= 2 { boost }
    else if m.level >= 2 and m.b.heat >= 2 and m.b.distance + 2 >= finish_for(m.level) and m.b.distance + 1 < finish_for(m.level) { boost }
    else if m.level >= 3 and m.b.heat >= 2 and m.a.distance >= m.b.distance + 2 { boost }
    else if m.level >= 2 and !turn_round(m.round) and m.b.distance == m.a.distance and m.b.distance + 4 < finish_for(m.level) { draft }
    else if m.b.distance < m.a.distance { draft }
    else if m.level >= 2 and turn_round(m.round) and m.b.distance == m.a.distance { draft }
    else { coast }

solo : Model, U8 -> Model
solo = |m, action|
    if m.outcome != 0 or m.a.choice != 0 or m.b.choice != 0 or !valid_choice(m.a, m.round, action) {
        m
    } else {
        resolve(m, action, cpu_choice(m))
    }

# Campaign flow: winning banks P1's heat score and advances (winning
# heat 3 starts a fresh campaign); losing, tying, or bailing out
# mid-heat retries the same heat with the banked score kept, so a
# failed heat cannot be farmed for points.
advance : Model -> Model
advance = |m|
    if m.outcome == 1 and m.level >= 3 {
        init(0)
    } else if m.outcome == 1 {
        fresh_heat(m.level + 1, m.banked + m.score_a)
    } else {
        fresh_heat(m.level, m.banked)
    }

update : Model, U64, Str -> Model
update = |m, _player, event|
    if event == "reset" {
        init(0)
    } else if event == "next" or event == "rematch" or event == "retry" or event == "restart" {
        advance(m)
    } else if event == "1" or event == "coast" {
        solo(m, coast)
    } else if event == "2" or event == "draft" {
        solo(m, draft)
    } else if event == "3" or event == "boost" {
        solo(m, boost)
    } else if event == "p1 coast" or event == "a" {
        choose(m, Bool.True, coast)
    } else if event == "p1 draft" or event == "s" {
        choose(m, Bool.True, draft)
    } else if event == "p1 boost" or event == "d" {
        choose(m, Bool.True, boost)
    } else if event == "p2 coast" or event == "j" {
        choose(m, Bool.False, coast)
    } else if event == "p2 draft" or event == "k" {
        choose(m, Bool.False, draft)
    } else if event == "p2 boost" or event == "l" {
        choose(m, Bool.False, boost)
    } else {
        m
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
    status = if m.outcome == 1 and m.level >= 3 {
        "CHAMPION! P1 wins heat 3 and the campaign. Press next for a new campaign, or reset."
    } else if m.outcome == 1 {
        "P1 wins heat ${m.level.to_str()}! Press next to bank ${m.score_a.to_str()} pts and race heat ${next_level}, or reset."
    } else if m.outcome == 2 {
        "P2 wins heat ${m.level.to_str()}. Press next to retry the heat (banked score kept), or reset."
    } else if m.outcome == 3 {
        "Photo finish: tie in heat ${m.level.to_str()}. Press next to retry the heat, or reset."
    } else if m.a.choice != 0 or m.b.choice != 0 {
        "Choice locked in: waiting for the other rider. Solo buttons need a fresh round."
    } else {
        "Choose: solo buttons resolve at once vs the CPU; hotseat waits for both riders."
    }
    "SLIPSTREAM SLEDS  HEAT ${m.level.to_str()}/3  ROUND ${m.round.to_str()}  ${lead}  FINISH ${finish.to_str()}m  BANKED ${m.banked.to_str()} pts\nGOAL  First to ${finish.to_str()}m wins the heat. Win all 3 heats to become champion; lose or tie and retry the heat.\nP1     ${m.a.distance.to_str()} m   HEAT ${m.a.heat.to_str()} ${heat_pips(m.a)}   SCORE ${m.score_a.to_str()}   ${a_choice}\n${track_line(m.a, finish)}\nP2/CPU ${m.b.distance.to_str()} m   HEAT ${m.b.heat.to_str()} ${heat_pips(m.b)}   SCORE ${m.score_b.to_str()}   ${b_choice}\n${track_line(m.b, finish)}\n${section}\n${draft_hint}. ${boost_hint}.\nButtons: [1 Coast] [2 Draft] [3 Boost] [next Next/Retry] [reset Reset]\nText: coast/draft/boost solo vs CPU; hotseat P1 a/s/d, P2 j/k/l (or p1 coast .. p2 boost)\n${status}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| {
    outcome = winner(m)
    "{\"level\":${m.level.to_str()},\"round\":${m.round.to_str()},\"finish\":${finish_for(m.level).to_str()},\"distance_p1\":${m.a.distance.to_str()},\"distance_p2\":${m.b.distance.to_str()},\"score_p1\":${m.score_a.to_str()},\"score_p2\":${m.score_b.to_str()},\"banked\":${m.banked.to_str()},\"app_result\":{\"app_id\":\"slipstream-sleds\",\"result_kind\":\"match\",\"players\":[\"P1\",\"P2\"],\"outcome\":\"${outcome}\",\"summary\":\"${outcome} in heat ${m.level.to_str()} at round ${m.round.to_str()}, score ${m.score_a.to_str()}-${m.score_b.to_str()}\"}}"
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
# campaign score need header space. Legacy S1 snapshots (heat 1, no
# banked score) still restore below.
snapshot : Model -> Str
snapshot = |m| {
    header = [83, 50, 48 + m.level, digit_byte(m.banked / 100000), digit_byte(m.banked / 10000), digit_byte(m.banked / 1000), digit_byte(m.banked / 100), digit_byte(m.banked / 10), digit_byte(m.banked), encode_choice(m.a.choice), encode_choice(m.b.choice)]
    encoded_tape = List.map(m.tape, encode_choice)
    bytes_to_str(List.concat(header, encoded_tape), "S2100000000")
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

restore_from : U8, U8, U64, U8, U8, List(U8), Str -> Model
restore_from = |version, level, banked, pending_a, pending_b, tape, text| {
    base = replay(fresh_heat(level, banked), tape, 0)
    pending =
        if base.outcome != 0 or (pending_a != 0 and !valid_choice(base.a, base.round, pending_a)) or (pending_b != 0 and !valid_choice(base.b, base.round, pending_b)) {
            base
        } else {
            { ..base, a: { ..base.a, choice: pending_a }, b: { ..base.b, choice: pending_b } }
        }
    canonical = if version == 1 { legacy_snapshot(pending) == text } else { snapshot(pending) == text }
    if (pending_a == 0 or pending_b == 0) and canonical and List.len(base.tape) == List.len(tape) { pending } else { init(0) }
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n >= 4 and n <= 100 and n % 2 == 0 and RocText.byte_at(bytes, 0) == 83 and RocText.byte_at(bytes, 1) == 49 {
        tape = List.map(List.drop_first(bytes, 4), decode_choice)
        restore_from(1, 1, 0, decode_choice(RocText.byte_at(bytes, 2)), decode_choice(RocText.byte_at(bytes, 3)), tape, text)
    } else if n >= 11 and n <= 220 and (n - 11) % 2 == 0 and RocText.byte_at(bytes, 0) == 83 and RocText.byte_at(bytes, 1) == 50 and RocText.byte_at(bytes, 2) >= 49 and RocText.byte_at(bytes, 2) <= 51 {
        banked = digit_value(RocText.byte_at(bytes, 3)) * 100000 + digit_value(RocText.byte_at(bytes, 4)) * 10000 + digit_value(RocText.byte_at(bytes, 5)) * 1000 + digit_value(RocText.byte_at(bytes, 6)) * 100 + digit_value(RocText.byte_at(bytes, 7)) * 10 + digit_value(RocText.byte_at(bytes, 8))
        tape = List.map(List.drop_first(bytes, 11), decode_choice)
        restore_from(2, RocText.byte_at(bytes, 2) - 48, banked, decode_choice(RocText.byte_at(bytes, 9)), decode_choice(RocText.byte_at(bytes, 10)), tape, text)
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
expect update(finish_tie, 1, "reset") == init(0)
expect update(finish_tie, 1, "p1 coast") == finish_tie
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
expect run(["3"]) == init(0) and Str.contains(view(init(0)), "Boost locked")
expect Str.contains(view(init(0)), "[1 Coast]") and Str.contains(view(init(0)), "[2 Draft]") and Str.contains(view(init(0)), "[3 Boost]") and Str.contains(view(init(0)), "[next") and Str.contains(view(init(0)), "[reset")
expect run(["coast"]) == run(["1"]) and run(["draft"]) == run(["2"]) and run(["boost"]) == init(0)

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
expect update(solo_lose, 1, "next") == init(0)
expect update(solo_lose, 1, "rematch") == update(solo_lose, 1, "next")
expect Str.contains(view(solo_lose), "retry the heat")

# Coasting every round photo-finishes; a tie also retries the heat.
solo_tie : Model
solo_tie = run(["1", "1", "1", "1", "1", "1", "1", "1", "1", "1", "1", "1"])
expect solo_tie.outcome == 3 and solo_tie.round == 12 and update(solo_tie, 1, "next") == init(0)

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
