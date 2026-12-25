# Simultaneous two-rider heat race. Track rounds 4, 8, and 12 are turns;
# riders never occupy or block one another, so a turn boost may pass cleanly.
Rider : { distance : U64, heat : U64, choice : U8 }
Model : { a : Rider, b : Rider, round : U64, outcome : U8, tape : List(U8) }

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

finish : U64
finish = 12

start_rider : Rider
start_rider = { distance: 0, heat: 0, choice: 0 }

init : U64 -> Model
init = |_seed| { a: start_rider, b: start_rider, round: 0, outcome: 0, tape: [] }

turn_round : U64 -> Bool
turn_round = |round| (round + 1) % 4 == 0

valid_choice : Rider, U64, U8 -> Bool
valid_choice = |rider, round, action|
    action == coast or action == draft or (action == boost and turn_round(round) and rider.heat >= 2)

charge : U64 -> U64
charge = |heat| if heat < 3 { heat + 1 } else { 3 }

# The old distances decide both drafting bonuses before either rider moves.
resolve : Model, U8, U8 -> Model
resolve = |m, action_a, action_b|
    if m.outcome != 0 or !valid_choice(m.a, m.round, action_a) or !valid_choice(m.b, m.round, action_b) {
        m
    } else {
        next_round = m.round + 1
        is_turn = turn_round(m.round)
        drafts_a = !is_turn and action_a == draft and m.a.distance < m.b.distance
        drafts_b = !is_turn and action_b == draft and m.b.distance < m.a.distance
        spent_a = if action_a == boost { m.a.heat - 2 } else { m.a.heat }
        spent_b = if action_b == boost { m.b.heat - 2 } else { m.b.heat }
        heat_a = if drafts_a { charge(spent_a) } else { spent_a }
        heat_b = if drafts_b { charge(spent_b) } else { spent_b }
        tied_draft_a = !is_turn and action_a == draft and m.a.distance == m.b.distance
        tied_draft_b = !is_turn and action_b == draft and m.a.distance == m.b.distance
        speed_a = if is_turn and action_a == boost { 3 } else if tied_draft_a { 0 } else { 1 }
        speed_b = if is_turn and action_b == boost { 3 } else if tied_draft_b { 0 } else { 1 }
        distance_a = m.a.distance + speed_a
        distance_b = m.b.distance + speed_b
        crossed_a = distance_a >= finish
        crossed_b = distance_b >= finish
        outcome = if crossed_a and crossed_b { 3 } else if crossed_a { 1 } else if crossed_b { 2 } else { 0 }
        {
            a: { distance: distance_a, heat: heat_a, choice: 0 },
            b: { distance: distance_b, heat: heat_b, choice: 0 },
            round: next_round,
            outcome: outcome,
            tape: List.append(List.append(m.tape, action_a), action_b),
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
# at once. The CPU boosts in turns when it has heat, drafts while trailing
# to earn heat, and coasts when tied or leading (a tied draft stalls at
# speed 0, so the CPU never picks it). Both choices enter the tape, so
# snapshots and replays are unchanged.
cpu_choice : Model -> U8
cpu_choice = |m|
    if turn_round(m.round) and m.b.heat >= 2 { boost }
    else if !turn_round(m.round) and m.b.distance < m.a.distance { draft }
    else { coast }

solo : Model, U8 -> Model
solo = |m, action|
    if m.outcome != 0 or m.a.choice != 0 or m.b.choice != 0 or !valid_choice(m.a, m.round, action) {
        m
    } else {
        resolve(m, action, cpu_choice(m))
    }

update : Model, U64, Str -> Model
update = |m, _player, event|
    if event == "reset" {
        init(0)
    } else if event == "1" {
        solo(m, coast)
    } else if event == "2" {
        solo(m, draft)
    } else if event == "3" {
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

view : Model -> Str
view = |m| {
    section = if turn_round(m.round) { "turn" } else { "straight" }
    a_choice = if m.a.choice == 0 { "waiting" } else { "ready" }
    b_choice = if m.b.choice == 0 { "waiting" } else { "ready" }
    status = if m.outcome == 0 { "${section}: choose together; a trailing draft on straights earns heat" } else if m.outcome == 3 { "Photo finish: tie. Reset / rematch." } else { "${winner(m)} wins. Reset / rematch." }
    track_a = Str.concat(Str.repeat("-", m.a.distance), ">")
    track_b = Str.concat(Str.repeat("-", m.b.distance), ">")
    lead = if m.a.distance > m.b.distance { "P1 leads" } else if m.b.distance > m.a.distance { "P2 leads" } else { "Dead heat" }
    "SLIPSTREAM SLEDS  ROUND ${m.round.to_str()}  ${lead}  FINISH ${finish.to_str()}m\nP1  ${m.a.distance.to_str()} m   HEAT ${m.a.heat.to_str()}   ${a_choice}\n${track_a}\nP2  ${m.b.distance.to_str()} m   HEAT ${m.b.heat.to_str()}   ${b_choice}\n${track_b}\n       Tied drafts tuck in; trailing drafts on straights earn heat. Spend 2 to boost 3 in turns.\nSOLO 1/2/3 Coast/Draft/Boost vs CPU   P1 a/s/d   P2 j/k/l\n${status}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| {
    outcome = winner(m)
    "{\"round\":${m.round.to_str()},\"distance_p1\":${m.a.distance.to_str()},\"distance_p2\":${m.b.distance.to_str()},\"app_result\":{\"app_id\":\"slipstream-sleds\",\"result_kind\":\"match\",\"players\":[\"P1\",\"P2\"],\"outcome\":\"${outcome}\",\"summary\":\"${outcome} at round ${m.round.to_str()}\"}}"
}

encode_choice : U8 -> U8
encode_choice = |action| 48 + action

decode_choice : U8 -> U8
decode_choice = |byte| if byte >= 48 and byte <= 51 { byte - 48 } else { 255 }

snapshot : Model -> Str
snapshot = |m| {
    pending = [83, 49, encode_choice(m.a.choice), encode_choice(m.b.choice)]
    encoded_tape = List.map(m.tape, encode_choice)
    bytes_to_str(List.concat(pending, encoded_tape), "S1")
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, index| match List.get(bytes, index) {
    Ok(value) => value
    Err(_) => 0
}

replay : Model, List(U8), U64 -> Model
replay = |m, tape, index|
    if index + 1 >= List.len(tape) {
        m
    } else {
        action_a = byte_at(tape, index)
        action_b = byte_at(tape, index + 1)
        next = resolve(m, action_a, action_b)
        if List.len(next.tape) == List.len(m.tape) { m } else { replay(next, tape, index + 2) }
    }

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 4 or n > 100 or n % 2 != 0 or byte_at(bytes, 0) != 83 or byte_at(bytes, 1) != 49 {
        init(0)
    } else {
        encoded_tape = List.drop_first(bytes, 4)
        tape = List.map(encoded_tape, decode_choice)
        base = replay(init(0), tape, 0)
        pending_a = decode_choice(byte_at(bytes, 2))
        pending_b = decode_choice(byte_at(bytes, 3))
        pending =
            if base.outcome != 0 or (pending_a != 0 and !valid_choice(base.a, base.round, pending_a)) or (pending_b != 0 and !valid_choice(base.b, base.round, pending_b)) {
                base
            } else {
                { ..base, a: { ..base.a, choice: pending_a }, b: { ..base.b, choice: pending_b } }
            }
        if (pending_a == 0 or pending_b == 0) and snapshot(pending) == text and List.len(base.tape) == List.len(tape) { pending } else { init(0) }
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
expect snapshot(init(0)) == "S100"

# Both riders may tuck in on every straight; turn movement still ends the
# slowest legal race at round 48. Every reachable journal must roundtrip.
slow_race : U64 -> Model
slow_race = |rounds| List.fold(List.repeat("", rounds), init(0), |m, _| update(update(m, 1, "p1 draft"), 2, "p2 draft"))
expect restore(snapshot(slow_race(13))) == slow_race(13)
expect slow_race(48).outcome == 3 and slow_race(48).round == 48
expect restore(snapshot(slow_race(48))) == slow_race(48)

# Solo CPU oracles: one key resolves a full round, the CPU drafts while
# trailing to earn heat and boosts in the turn, and a solo race replays.
solo_race : Model
solo_race = run(["1", "1", "1", "1"])
expect solo_race.round == 4 and solo_race.a.distance == 4 and solo_race.b.distance == 4
expect restore(snapshot(solo_race)) == solo_race
expect run(["2"]).round == 1 and run(["2"]).a.distance == 0 and run(["2"]).b.distance == 1
expect solo({ ..init(0), a: { distance: 2, heat: 0, choice: 0 }, b: { distance: 1, heat: 0, choice: 0 } }, coast).b.heat == 1
expect solo({ ..init(0), round: 3, a: { distance: 3, heat: 0, choice: 0 }, b: { distance: 3, heat: 2, choice: 0 } }, coast).b.distance == 6
expect Str.contains(view(solo_race), "SOLO") and Str.contains(view(solo_race), "Dead heat")
