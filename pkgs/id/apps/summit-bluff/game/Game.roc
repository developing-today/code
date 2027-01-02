# Liar's dice. Every challenge costs exactly one die. Ones are ordinary.
# Bids 1..72 are ordered by count first and then by face. Zero challenges.
import lib.RocText
import rng.Rng
import kit.Tape
import primitives.Cohort

Model : {
    seed : U64, rng : U64, humans : U64, difficulty : U64, seat : U64,
    scores : List(U64), path : Str, notice : Str, done : Bool,
    dice : List(U64), bid : U64, bidder : U64, cursor : U64,
    round : U64, handicap : U64, points : List(U64), note : U64, alert : Str,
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

seats : List(U64)
seats = [1, 2, 3, 4]

put : List(U64), U64, U64 -> List(U64)
put = |items, i, n| match List.set(items, i, n) {
    Ok(changed) => changed
    Err(_) => items
}

char_at : Str, U64 -> Str
char_at = |s, i| match List.get(Str.to_utf8(s), i) {
    Ok(b) => RocText.text_of([b])
    Err(_) => ""
}

number : List(U8), U64, U64 -> U64
number = |bytes, start, len| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: start, len: len }))) {
    Ok(n) => n
    Err(_) => 0
}

roll : Model -> Model
roll = |m| {
    initial = { rng: m.rng, dice: [] }
    rolled = List.fold(List.repeat("", 12), initial, |acc, _v| {
        draw = Rng.park_miller_sample(acc.rng, 6)
        { rng: draw.rng, dice: List.append(acc.dice, draw.index + 1) }
    })
    { ..m, rng: rolled.rng, dice: rolled.dice, bid: 0, bidder: 0 }
}

# Human seats start with 3 - handicap dice; CPU seats always start
# with 3. The handicap is the escalation past Hard (see next_match).
start_scores : U64, U64 -> List(U64)
start_scores = |humans, handicap| List.map(seats, |p| if p <= humans { 3 - handicap } else { 3 })

init : U64 -> Model
init = |seed| roll({
    seed: seed % 2147483646, rng: seed % 2147483646 + 1, humans: 1, difficulty: 2, seat: 1,
    scores: [3, 3, 3, 3], path: "", notice: "No wilds. Last cup wins.", done: Bool.False,
    dice: [], bid: 0, bidder: 0, cursor: 1,
    round: 1, handicap: 0, points: [0, 0, 0, 0], note: 0, alert: "",
})

cup : Model, U64 -> List(U64)
cup = |m, p| List.sublist(m.dice, { start: (p - 1) * 3, len: (List.get(m.scores, p - 1) ?? 0) })

count : List(U64), U64 -> U64
count = |dice, face| List.len(List.keep_if(dice, |die| die == face))

total : Model -> U64
total = |m| List.fold(m.scores, 0, |n, size| n + size)

following : List(U64), U64 -> U64
following = |scores, p| {
    order = List.map(seats, |i| (p + i - 1) % 4 + 1)
    (List.get(List.keep_if(order, |next| (List.get(scores, next - 1) ?? 0) > 0), 0) ?? 0)
}

quantity : U64 -> U64
quantity = |bid| (bid + 5) / 6

pip : U64 -> U64
pip = |bid| if bid == 0 { 0 } else { (bid - 1) % 6 + 1 }

label : U64 -> Str
label = |bid| "${quantity(bid).to_str()} x ${pip(bid).to_str()}"

# Junk input never moves the game: it only sets a canonical alert
# (note code + text). Every valid action clears it, so an alerted
# state is exactly the state the junk arrived in, which is what
# snapshot validation relies on. Code 8 is help, legal anywhere.
alert_text : U64 -> Str
alert_text = |code|
    if code == 1 { "No move: unknown command. Buttons show the legal moves." }
    else if code == 2 { "No move: not your turn, cup covered, or setup locked. Buttons show the legal moves." }
    else if code == 3 { "No move: no bid to challenge yet. Open with a bid." }
    else if code == 4 { "No move: maximum bid stands. Challenge it." }
    else if code == 5 { "No move: match over. Next or reset." }
    else if code == 6 { "No move: already at the lowest raise." }
    else if code == 7 { "No move: already at the highest raise." }
    else if code == 8 { "Help: raise the bid or challenge it. A lost challenge costs one die; 0 dice is out; last cup wins. Buttons are exact commands." }
    else { "" }

with_alert : Model, U64 -> Model
with_alert = |m, code| { ..m, note: code, alert: alert_text(code) }

cleared : Model -> Model
cleared = |m| { ..m, note: 0, alert: "" }

# A covered cup has cursor 0. One step above the maximum means challenge only.
prepare : Model -> Model
prepare = |m| { ..m, cursor: if m.done or m.humans > 1 or cpu(m) { 0 } else { m.bid + 1 } }

position : Model, U64 -> Model
position = |m, code| {
    last = total(m) * 6
    upper = if m.bid == last { last + 1 } else { last }
    if m.done or cpu(m) or code <= 10 + m.bid or code > 10 + upper { m }
    else { { ..m, cursor: code - 10 } }
}

# The CPU takes only its own dice, public table size, standing bid and
# level. It cannot see the other cups or the random state.
policy : List(U64), U64, U64, U64 -> U64
policy = |mine, size, bid, level| {
    others = size - List.len(mine)
    known = count(mine, pip(bid))
    need = quantity(bid)
    if bid == size * 6 { 0 }
    else if level == 1 { if need > 2 { 0 } else { bid + 1 } }
    else if level == 2 {
        if need > known + (others + 5) / 6 { 0 }
        else if bid == 0 {
            # Open on the most-supported face, never the literal
            # first die: the bid must not read out the cup order.
            List.fold([1, 2, 3, 4, 5, 6], 1, |best, face|
                if count(mine, face) >= count(mine, best) { face } else { best })
        }
        else { bid + 1 }
    }
    else {
        # Prefer the most strongly supported legal raise. Break ties by
        # keeping the quantity low. A lone rival's word merits some credit.
        candidates = List.map([1, 2, 3, 4, 5, 6], |face| {
            q = if face > pip(bid) and bid > 0 { need } else { need + 1 }
            strength = 6 * count(mine, face) + others
            { bid: (q - 1) * 6 + face, cost: 6 * q + 30 - strength }
        })
        best = List.fold(candidates, { bid: 0, cost: 200 }, |prev, option|
            if option.bid > size * 6 { prev }
            else if option.cost < prev.cost or (option.cost == prev.cost and option.bid < prev.bid) { option }
            else { prev })
        if need * 6 > known * 6 + others + 5 or best.cost > 34 { 0 }
        else { best.bid }
    }
}

challenge : Model -> Model
challenge = |m| {
    face = pip(m.bid)
    actual = List.fold(seats, 0, |n, p| n + count(cup(m, p), face))
    loser = if actual >= quantity(m.bid) { m.seat } else { m.bidder }
    left = (List.get(m.scores, loser - 1) ?? 0) - 1
    scores = put(m.scores, loser - 1, left)
    survivors = List.keep_if(seats, |p| (List.get(scores, p - 1) ?? 0) > 0)
    done = List.len(survivors) == 1
    opener = if left > 0 { loser } else { following(scores, loser) }
    notice = "P${m.bidder.to_str()} bid ${label(m.bid)}. Saw ${actual.to_str()}. P${loser.to_str()} -1 die."
    winner = if loser == m.seat { m.bidder } else { m.seat }
    points = put(m.points, winner - 1, (List.get(m.points, winner - 1) ?? 0) + 100)
    next = { ..cleared(m), seat: opener, scores: scores, done: done, notice: notice, points: points }
    prepare(if done { next } else { roll(next) })
}

commit : Model, U64 -> Model
commit = |m, bid|
    if bid == 0 and m.bid != 0 { challenge({ ..m, path: "${m.path}10" }) }
    else if bid <= m.bid or bid > total(m) * 6 { m }
    else {
        code = 10 + bid
        prepare({ ..cleared(m), path: "${m.path}${code.to_str()}", bid: bid, bidder: m.seat, seat: following(m.scores, m.seat), notice: "P${m.seat.to_str()} bid ${label(bid)}." })
    }

restore_move : Model, U64 -> Model
restore_move = |m, code| if code < 10 { m } else { commit(m, code - 10) }

move : Model, Str -> Model
move = |m, key| {
    limit = total(m) * 6
    step = if key == "w" or key == "s" { 6 } else { 1 }
    if m.bid == limit { with_alert(m, 4) }
    else if key == "a" or key == "s" {
        if m.cursor == m.bid + 1 { with_alert(m, 6) }
        else { { ..cleared(m), cursor: if m.cursor <= step + m.bid { m.bid + 1 } else { m.cursor - step } } }
    }
    else if key == "d" or key == "w" {
        if m.cursor == limit { with_alert(m, 7) }
        else { { ..cleared(m), cursor: if m.cursor + step > limit { limit } else { m.cursor + step } } }
    }
    else { with_alert(m, 1) }
}

## Score: 100 per challenge won, 100 per die still in your cup,
## +500 for the last cup. Grade is P1's, settled at match end.
seat_points : Model, U64 -> U64
seat_points = |m, p| (List.get(m.points, p - 1) ?? 0) + (List.get(m.scores, p - 1) ?? 0) * 100 + (if m.done and (List.get(m.scores, p - 1) ?? 0) > 0 { 500 } else { 0 })

grade : Model -> Str
grade = |m| {
    score = seat_points(m, 1)
    if !m.done { "-" }
    else if (List.get(m.scores, 0) ?? 0) > 0 {
        if score >= 1000 { "S" } else if score >= 800 { "A" } else { "B" }
    }
    else if score >= 300 { "C" }
    else if score >= 200 { "D" }
    else if score >= 100 { "E" }
    else { "F" }
}

# A fresh match on the next seed with the setup kept. Reset and
# next both come through here, so neither replays known dice
# (reset farming) nor wipes humans/difficulty/round/handicap.
fresh : Model, U64, U64, U64 -> Model
fresh = |m, difficulty, round, handicap| prepare({
    ..init(m.seed + 1), humans: m.humans, difficulty: difficulty,
    round: round, handicap: handicap, scores: start_scores(m.humans, handicap),
})

# Winning escalates: difficulty up to Hard, then human seats start
# a die down (to 1), then the ladder restarts at Easy full cups.
# Losing retries the same round on a new seed.
next_match : Model -> Model
next_match = |m|
    if (List.get(m.scores, 0) ?? 0) == 0 { fresh(m, m.difficulty, m.round, m.handicap) }
    else if m.difficulty < 3 { fresh(m, m.difficulty + 1, if m.round >= 99 { 99 } else { m.round + 1 }, m.handicap) }
    else if m.handicap < 2 { fresh(m, 3, if m.round >= 99 { 99 } else { m.round + 1 }, m.handicap + 1) }
    else { fresh(m, 1, if m.round >= 99 { 99 } else { m.round + 1 }, 0) }

# Typed commands canonicalise before dispatch: ASCII case folds and
# brackets/spaces strip, so the uppercase keys the README and view
# advertise (U/V/A/D/W/S/X/Z/C/N) and bracketed button labels drive
# the same commands as their lowercase forms. A bare space still
# reveals. Advance runs every CPU seat in a row (each still goes
# through "c", so the saved path replays seat by seat).
normalize : Str -> Str
normalize = |raw| {
    clean = RocText.text_of(List.keep_if(
        List.map(Str.to_utf8(raw), |b| if b >= 65 and b <= 90 { b + 32 } else { b }),
        |b| b != 32 and b != 9 and b != 91 and b != 93))
    if raw == " " { "x" }
    else if clean == "advance" or clean == "run" { "r" }
    else { clean }
}

update : Model, U64, Str -> Model
update = |m, _pid, raw_input| {
    raw_key = normalize(raw_input)
    key = if raw_key == "left" { "a" }
        else if raw_key == "right" { "d" }
        else if raw_key == "up" { "w" }
        else if raw_key == "down" { "s" }
        else if raw_key == "bid" or raw_key == "reveal" or raw_key == "enter" or raw_key == " " { "x" }
        else if raw_key == "challenge" { "z" }
        else if raw_key == "cpu" { "c" }
        else if raw_key == "humans" { "u" }
        else if raw_key == "level" { "v" }
        else if raw_key == "next" { "n" }
        else { raw_key }
    if key == "help" { with_alert(m, 8) }
    else if key == "reset" { fresh(m, m.difficulty, m.round, m.handicap) }
    else if key == "n" and m.done { next_match(m) }
    else if m.done { with_alert(m, 5) }
    else if m.path == "" and key == "u" { prepare({ ..cleared(m), humans: m.humans % 4 + 1, scores: start_scores(m.humans % 4 + 1, m.handicap) }) }
    else if m.path == "" and key == "v" { { ..cleared(m), difficulty: m.difficulty % 3 + 1 } }
    else if cpu(m) {
        if key == "r" {
            List.fold(List.repeat("", 64), m, |acc, _v|
                if cpu(acc) { update(acc, 1, "c") } else { acc })
        }
        else if key == "c" { commit(m, policy(cup(m, m.seat), total(m), m.bid, m.difficulty)) }
        else { with_alert(m, 2) }
    }
    else if key == "c" or key == "r" or key == "u" or key == "v" { with_alert(m, 2) }
    else if m.cursor == 0 {
        if key == "x" { position(cleared(m), 11 + m.bid) } else { with_alert(m, 2) }
    }
    else if key == "x" {
        if m.bid == total(m) * 6 { with_alert(m, 4) } else { commit(m, m.cursor) }
    }
    else if key == "z" {
        if m.bid == 0 { with_alert(m, 3) } else { commit(m, 0) }
    }
    else if key == "a" or key == "d" or key == "w" or key == "s" { move(m, key) }
    else { with_alert(m, 1) }
}

view : Model -> Str
view = |m| {
    header = "SUMMIT BLUFF  round ${m.round.to_str()}  ${total(m).to_str()} dice"
    goal = "GOAL: be the last cup standing. Raise the bid or challenge it; ones are ordinary, no wilds."
    danger =
        if m.done { "" }
        else if m.bid == total(m) * 6 and m.bid > 0 { "\nDANGER: maximum bid stands; only a challenge remains." }
        else if (List.get(m.scores, m.seat - 1) ?? 0) == 1 { "\nDANGER: P${m.seat.to_str()} has 1 die; a lost challenge eliminates them." }
        else { "\nDANGER: a lost challenge costs one die; 0 dice is out." }
    bid = if m.bid == 0 { "none" } else { "P${m.bidder.to_str()}  ${label(m.bid)}" }
    mine =
        if m.cursor == 0 { "hidden" }
        else { Str.join_with(List.map(cup(m, m.seat), |n| char_at("-123456", n)), " ") }
    raise = if m.cursor == 0 or m.cursor > total(m) * 6 { "-" } else { label(m.cursor) }
    banner =
        if !m.done { "" }
        else if (List.get(m.scores, 0) ?? 0) > 0 and m.humans == 1 { "\nYOU WIN - grade ${grade(m)} (score ${seat_points(m, 1).to_str()}). Next escalates." }
        else if m.humans == 1 { "\nYOU LOSE - grade ${grade(m)} (score ${seat_points(m, 1).to_str()}). Next retries this round." }
        else { "\n${outcome(m)} wins - P1 grade ${grade(m)} (score ${seat_points(m, 1).to_str()})." }
    hint =
        if m.done { "Match over." }
        else if cpu(m) { "Cup covered. Advance the CPU." }
        else if m.cursor == 0 { "Pass to P${m.seat.to_str()}, then reveal." }
        else if m.bid == total(m) * 6 { "Challenge the maximum." }
        else { "A/D +/-1  W/S +/-6  X bid  Z challenge" }
    # Neutral arithmetic on your own visible cup only: no verdict
    # on whether challenging wins. That judgement is the game.
    feedback =
        if m.done or m.cursor == 0 or m.bid == 0 { "" }
        else {
            have = count(cup(m, m.seat), pip(m.bid))
            "\nYour cup has ${have.to_str()} of the bid face; ${quantity(m.bid).to_str()} needed in total."
        }
    alert = if m.alert == "" { "" } else { "\n${m.alert}" }
    score_line = Str.join_with(List.map(seats, |p| "P${p.to_str()} ${seat_points(m, p).to_str()}"), "   ")
    "${header}\n${goal}${danger}\n${standings(m)}\nScore  ${score_line}\nBid  ${bid}\nCup  ${mine}\nRaise  ${raise}\n${m.notice}${feedback}${banner}${alert}\n${hint}\n${settings(m)}\n${buttons(m)}"
}

# Verbatim state-aware Buttons row: every label is an exact typed
# command, and only currently legal moves are offered.
buttons : Model -> Str
buttons = |m| {
    setup = if m.path == "" { " [humans] [level]" } else { "" }
    if m.done { "Buttons: [next] [reset] [help]" }
    else if cpu(m) { "Buttons: [cpu] [advance] [reset] [help]" }
    else if m.cursor == 0 { "Buttons: [reveal]${setup} [reset] [help]" }
    else if m.bid == total(m) * 6 and m.bid > 0 { "Buttons: [challenge] [reset] [help]" }
    else if m.bid == 0 { "Buttons: [left] [right] [up] [down] [bid]${setup} [reset] [help]" }
    else { "Buttons: [left] [right] [up] [down] [bid] [challenge] [reset] [help]" }
}

high : List(U64) -> U64
high = |values| List.fold(values, 0, |a, b| if a > b { a } else { b })

outcome : Model -> Str
outcome = |m|
    if !m.done { "in_progress" }
    else {
        best = high(m.scores)
        leaders = List.keep_if(seats, |p| (List.get(m.scores, p - 1) ?? 0) == best)
        if List.len(leaders) > 1 { "draw" } else { "p${(List.get(leaders, 0) ?? 0).to_str()}" }
    }

cpu : Model -> Bool
cpu = |m| !m.done and m.seat > m.humans

standings : Model -> Str
standings = |m| Str.join_with(List.map(seats, |p| {
    who = if p > m.humans { "C" } else { "P" }
    "${who}${p.to_str()} ${(List.get(m.scores, p - 1) ?? 0).to_str()}"
}), "   ")

settings : Model -> Str
settings = |m| {
    level = if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }
    if m.done { "${outcome(m)}  /  next or reset" }
    else if cpu(m) { "P${m.seat.to_str()} CPU  /  cpu one seat, advance runs CPU seats" }
    else if m.path == "" { "humans ${m.humans.to_str()}  level ${level}  handicap ${m.handicap.to_str()}" }
    else { "P${m.seat.to_str()} to play" }
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty == 1 { "easy" } else if m.difficulty == 3 { "hard" } else { "normal" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    phase = outcome(m)
    score = seat_points(m, 1).to_str()
    automatic = if cpu(m) { "true" } else { "false" }
    summary = "Summit Bluff ${phase}, ${standings(m)}"
    result = "{\"app_id\":\"summit-bluff\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score},\"outcome\":\"${phase}\",\"summary\":\"${summary}\"}"
    points = "\"p1\":${(List.get(m.scores, 0) ?? 0).to_str()},\"p2\":${(List.get(m.scores, 1) ?? 0).to_str()},\"p3\":${(List.get(m.scores, 2) ?? 0).to_str()},\"p4\":${(List.get(m.scores, 3) ?? 0).to_str()}"
    "{${points},\"score_p1\":${seat_points(m, 1).to_str()},\"score_p2\":${seat_points(m, 2).to_str()},\"score_p3\":${seat_points(m, 3).to_str()},\"score_p4\":${seat_points(m, 4).to_str()},\"grade\":\"${grade(m)}\",\"round\":${m.round.to_str()},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${automatic},\"score\":${score},\"app_result\":${result}}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |acc, b| update(acc, 1, b))

# Recompute scores, points and secret information from the seed.
# Reject noncanonical, invalid or trailing actions by exact
# round-trip equality. S5 adds round/handicap/alert-note to the
# legacy S4 header; S4 snapshots still restore additively with
# round 1, handicap 0 and no alert. At most 11 challenges and
# six times (12 + 11 + ... + 2) raises: two digits per action
# and a 21-byte header give a hard 967-byte cap (963 for S4).
snapshot : Model -> Str
snapshot = |m| {
    seed = m.seed + 10000000000
    round = if m.round < 10 { "0${m.round.to_str()}" } else { m.round.to_str() }
    "S5${seed.to_str()}${m.humans.to_str()}${m.difficulty.to_str()}${round}${m.handicap.to_str()}${m.note.to_str()}${(10 + m.cursor).to_str()}${m.path}"
}

snapshot_legacy : Model -> Str
snapshot_legacy = |m| {
    seed = m.seed + 10000000000
    "S4${seed.to_str()}${m.humans.to_str()}${m.difficulty.to_str()}${(10 + m.cursor).to_str()}${m.path}"
}

# An alert is only reachable in the state its junk arrived in
# (valid actions clear it), so forged note/state pairs reject.
note_ok : Model, U64 -> Bool
note_ok = |m, code|
    if code == 0 or code == 8 { Bool.True }
    else if code == 5 { m.done }
    else if m.done { Bool.False }
    else if code == 2 { Bool.True }
    else if cpu(m) or m.cursor == 0 { Bool.False }
    else if code == 1 { Bool.True }
    else if code == 3 { m.bid == 0 }
    else if code == 4 { m.bid > 0 and m.bid == total(m) * 6 }
    else if code == 6 { m.bid < total(m) * 6 and m.cursor == m.bid + 1 }
    else if code == 7 { m.bid < total(m) * 6 and m.cursor == total(m) * 6 }
    else { Bool.False }

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    legacy = char_at(s, 1) == "4"
    header = if legacy { 17 } else { 21 }
    if char_at(s, 0) != "S" or (char_at(s, 1) != "4" and char_at(s, 1) != "5") or n < header or n > header + 946 or n % 2 == 0 {
        init(0)
    } else {
        seed = number(bytes, 2, 11)
        humans = number(bytes, 13, 1)
        difficulty = number(bytes, 14, 1)
        round = if legacy { 1 } else { number(bytes, 15, 2) }
        handicap = if legacy { 0 } else { number(bytes, 17, 1) }
        note = if legacy { 0 } else { number(bytes, 18, 1) }
        cursor_code = if legacy { number(bytes, 15, 2) } else { number(bytes, 19, 2) }
        if seed < 10000000000 or humans < 1 or humans > 4 or difficulty < 1 or difficulty > 3 or round < 1 or round > 99 or handicap > 2 or note > 8 {
            init(0)
        } else {
            start = init(seed - 10000000000)
            ready = { ..start, humans: humans, difficulty: difficulty, round: round, handicap: handicap, scores: start_scores(humans, handicap) }
            base = prepare(ready)
            steps = List.map_with_index(List.repeat("", (n - header) / 2), |_v, i| i)
            replay = List.fold(steps, base, |m, i| {
                code = number(bytes, header + i * 2, 2)
                if m.done { m }
                else if cpu(m) { update(m, 1, "c") }
                else { restore_move(m, code) }
            })
            positioned = position(replay, cursor_code)
            candidate = if note == 0 { positioned } else { with_alert(positioned, note) }
            canonical = if legacy { snapshot_legacy(candidate) == s } else { snapshot(candidate) == s }
            if canonical and note_ok(candidate, note) { candidate } else { init(0) }
        }
    }
}

# Oracles: setup cycles, ABI projections and junk-input alerts.
# Junk never changes dice/scores/path/cursor; it only sets the
# canonical alert, and alerted states still snapshot-restore.
expect play(init(3), "uuuuvvv").humans == 1 and play(init(3), "uuuuvvv").difficulty == 2
expect play(init(3), "uuvv").humans == 3 and play(init(3), "uuvv").difficulty == 1
expect restore(snapshot(play(init(3), "uuvv"))) == play(init(3), "uuvv")
expect restore("bad") == init(0) and restore("XK1000000000012") == init(0)
expect {
    junk = update(init(10), 1, "tick")
    junk.note == 1 and junk.dice == init(10).dice and junk.path == "" and junk.cursor == 1 and
        Str.contains(view(junk), "No move: unknown command") and restore(snapshot(junk)) == junk
}
expect play(init(2), "z").note == 3 and play(init(2), "c").note == 2 and play(init(2), "b").note == 1
expect play(init(2), "a").note == 6 and play(init(2), "a").cursor == 1
expect {
    opened = play(init(3), "x")
    locked = play(opened, "u")
    locked.note == 2 and locked.humans == 1 and locked.path == opened.path and restore(snapshot(locked)) == locked
}
expect layout(init(4), 320, 480) == view(init(4)) and Str.starts_with(wants(init(4)), "{")
expect Str.contains(records(init(3)), "\"cpu\":false") and Str.contains(records(init(3)), "\"humans\":1")
expect Str.contains(records(init(3)), "\"score\":300") and Str.contains(records(init(3)), "\"grade\":\"-\"")
expect outcome({ ..init(4), done: Bool.True, scores: [2, 4, 4, 1] }) == "draw"
expect outcome({ ..init(4), done: Bool.True, scores: [2, 3, 4, 1] }) == "p3"

# Oracles: monotone bid ordering, hidden hands and challenge resolution.
expect label(1) == "1 x 1" and label(6) == "1 x 6" and label(7) == "2 x 1" and label(72) == "12 x 6"
expect List.all(init(1).dice, |die| die >= 1 and die <= 6) and List.len(init(1).dice) == 12
expect play(init(2), "wwasd").cursor == 7
expect play(init(2), "wwwwwwwwwwww").cursor == 72 and following([1, 0, 1, 0], 3) == 1
expect {
    first = play(init(9), "uuu")
    open = play(first, "xdw")
    second = play(open, "x")
    covered_junk = play(second, "a")
    Str.contains(view(first), "Cup  hidden") and Str.contains(view(open), "Raise  2 x 2") and
        restore(snapshot(open)) == open and Str.contains(view(second), "Cup  hidden") and
        covered_junk.note == 2 and covered_junk.path == second.path and covered_junk.seat == second.seat and
        play(second, "xs").cursor == 9 and restore(snapshot(second)) == second and
        Str.contains(view(first), "Buttons: [reveal] [humans] [level] [reset] [help]")
}
expect {
    start = { ..init(3), dice: List.repeat(4, 12) }
    correct = challenge(commit(start, 4))
    false_bid = challenge(commit(start, 3))
    correct.scores == [3, 2, 3, 3] and correct.seat == 2 and false_bid.scores == [2, 3, 3, 3] and
        false_bid.bid == 0 and false_bid.seat == 1 and Str.contains(correct.notice, "Saw 12") and
        correct.points == [100, 0, 0, 0] and false_bid.points == [0, 100, 0, 0]
}
expect {
    start = { ..init(0), dice: List.repeat(2, 12), scores: [1, 0, 1, 0], humans: 4 }
    highest = play(start, "wwx")
    loser = play(highest, "xz")
    highest.bid == 12 and highest.seat == 3 and play(highest, "xxd").cursor == 13 and
        play(highest, "xx").note == 4 and
        Str.contains(view(play(highest, "x")), "Buttons: [challenge] [reset] [help]") and
        Str.contains(view(play(highest, "x")), "DANGER: maximum bid") and
        loser.done and outcome(loser) == "p3" and loser.scores == [0, 0, 1, 0] and
        count(cup(loser, 1), 2) == 0 and count(cup(loser, 3), 2) == 1
}
expect {
    midway = play(init(3), "dx")
    cpu_junk = play(midway, "b")
    cpu(midway) and Str.contains(records(midway), "\"cpu\":true") and
        cpu_junk.note == 2 and cpu_junk.path == midway.path and cpu_junk.seat == midway.seat and
        Str.contains(view(midway), "Buttons: [cpu] [advance] [reset] [help]") and
        restore(snapshot(midway)) == midway and commit(midway, 2) == midway and commit(midway, 73) == midway
}
expect policy([6, 6, 6], 12, 0, 1) == 1 and policy([6, 6, 6], 12, 0, 2) == 6
expect policy([5, 2, 2], 12, 0, 2) == 2 and policy([2, 5, 5], 12, 0, 2) == 5
expect policy([6, 6, 6], 12, 6, 3) == 12 and policy([1], 2, 12, 3) == 0
expect List.all([1, 2, 3], |level| {
    bids = List.map_with_index(List.repeat("", 73), |_v, i| i)
    List.all(bids, |bid| {
        action = policy([2, 5, 5], 12, bid, level)
        (action == 0 and bid != 0) or (action > bid and action <= 72)
    })
})

# A full game must end with exactly one cup left, including when the
# last local player is eliminated and the computers finish on their own.
finish = List.fold(List.repeat("", 473), play(init(2147483645), "v"), |m, _v|
    if m.done { m }
    else if cpu(m) { update(m, 1, "c") }
    else { commit(m, policy(cup(m, m.seat), total(m), m.bid, m.difficulty)) })
expect finish.done and !cpu(finish) and outcome(finish) != "in_progress" and outcome(finish) != "draw"
expect List.len(List.keep_if(finish.scores, |n| n != 0)) == 1 and total(finish) <= 3
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}11") == init(0)
expect play(finish, "a").note == 5 and play(finish, "a").scores == finish.scores and play(finish, "a").path == finish.path
expect Str.contains(view(finish), "GOAL:") and Str.contains(view(finish), "grade") and
    Str.contains(view(finish), "Buttons: [next] [reset] [help]") and Str.contains(records(finish), "summit-bluff")

# Win and lose to completion, grades S-F, escalating next, and
# reset preserving setup on a fresh seed (no known-dice farming).
expect {
    base = { ..init(3), dice: List.repeat(2, 12), scores: [1, 0, 1, 0], bidder: 3, seat: 1 }
    won = update({ ..base, bid: 12, cursor: 13 }, 1, "z")
    lost = update({ ..base, bid: 8, cursor: 9 }, 1, "z")
    escalated = update(won, 1, "next")
    retried = update(lost, 1, "next")
    won.done and outcome(won) == "p1" and grade(won) == "B" and seat_points(won, 1) == 700 and
        Str.contains(view(won), "YOU WIN - grade B") and
        lost.done and outcome(lost) == "p3" and grade(lost) == "F" and
        Str.contains(view(lost), "YOU LOSE - grade F") and
        escalated.round == 2 and escalated.difficulty == 3 and escalated.seed == 4 and escalated.scores == [3, 3, 3, 3] and
        retried.round == 1 and retried.difficulty == 2 and retried.seed == 4 and !retried.done
}
expect grade({ ..init(4), done: Bool.True, scores: [3, 0, 0, 0], points: [200, 0, 0, 0] }) == "S"
expect grade({ ..init(4), done: Bool.True, scores: [3, 0, 0, 0] }) == "A"
expect grade({ ..init(4), done: Bool.True, scores: [0, 1, 0, 0], points: [300, 0, 0, 0] }) == "C"
expect grade({ ..init(4), done: Bool.True, scores: [0, 1, 0, 0], points: [200, 0, 0, 0] }) == "D"
expect grade({ ..init(4), done: Bool.True, scores: [0, 1, 0, 0], points: [100, 0, 0, 0] }) == "E"
expect {
    reset = update(play(init(3), "uuvx"), 1, "reset")
    reset.seed == 4 and reset.humans == 3 and reset.difficulty == 3 and reset.round == 1 and
        reset.path == "" and reset.scores == [3, 3, 3, 3] and reset.cursor == 0
}
expect {
    hard_won = { ..init(3), done: Bool.True, scores: [2, 0, 0, 0], difficulty: 3, round: 5 }
    next = update(hard_won, 1, "next")
    next.round == 6 and next.difficulty == 3 and next.handicap == 1 and next.scores == [2, 3, 3, 3] and
        restore(snapshot(next)) == next
}

# Buttons/aliases, GOAL/DANGER, neutral cup arithmetic, snapshots.
expect Str.contains(view(init(3)), "GOAL:") and Str.contains(view(init(3)), "DANGER:")
expect Str.contains(view(init(3)), "Buttons: [left] [right] [up] [down] [bid] [humans] [level] [reset] [help]")
expect Str.contains(view(init(3)), "Score  P1 300")
expect update(init(2), 1, "right").cursor == 2 and update(init(3), 1, "level").difficulty == 3
expect update(init(2), 1, "challenge").note == 3 and update(init(2), 1, "help").note == 8
expect restore(snapshot(update(init(2), 1, "help"))) == update(init(2), 1, "help")
expect seat_points(finish, 1) + seat_points(finish, 2) + seat_points(finish, 3) + seat_points(finish, 4) >= 500
expect {
    rematch = update(finish, 1, "next")
    !rematch.done and rematch.seed == 0 and rematch.humans == finish.humans
}
expect {
    start = { ..init(3), dice: List.repeat(4, 12), humans: 4 }
    raised = play(commit(start, 4), "x")
    Str.contains(view(raised), "Your cup has 3 of the bid face; 1 needed") and
        !Str.contains(view(raised), "covers the bid") and !Str.contains(view(raised), "cannot be true")
}
expect Str.starts_with(snapshot(init(3)), "S5") and restore(snapshot(init(3))) == init(3)
expect restore("S4100000000033110") == play(init(3), "uuvv")
expect restore("S51000000000312010911") == init(0)
expect restore("S51000000000312013011") == init(0)
expect restore("S51000000000312000011") == init(0)

# Canonicalisation + CPU cascade: uppercase/bracketed keys match
# lowercase, and advance lands exactly where pressing c seat by
# seat does, snapshot included.
expect {
    midway = play(init(3), "dx")
    advanced = update(midway, 1, "Advance")
    stepped = List.fold(List.repeat("", 64), midway, |acc, _v|
        if cpu(acc) { update(acc, 1, "c") } else { acc })
    update(init(3), 1, "U").humans == 2 and update(init(3), 1, "[V]").difficulty == 3 and
        update(init(2), 1, "D").cursor == 2 and cpu(midway) and advanced == stepped and
        !cpu(advanced) and restore(snapshot(advanced)) == advanced and
        update(init(3), 1, "advance").note == 2
}

# Oracle: Dynamic Cohort reflects live difficulty changes in records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "v")
    m_easy = update(m_hard, 1, "v")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_norm), "\"score_multiplier_pct\":100")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}
