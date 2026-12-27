# Liar's dice. Every challenge costs exactly one die. Ones are ordinary.
# Bids 1..72 are ordered by count first and then by face. Zero challenges.
import lib.RocText
import rng.Rng
import kit.Tape

Model : {
    seed : U64, rng : U64, humans : U64, difficulty : U64, seat : U64,
    scores : List(U64), path : Str, notice : Str, done : Bool,
    dice : List(U64), bid : U64, bidder : U64, cursor : U64,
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

init : U64 -> Model
init = |seed| roll({
    seed: seed % 2147483646, rng: seed % 2147483646 + 1, humans: 1, difficulty: 2, seat: 1,
    scores: [3, 3, 3, 3], path: "", notice: "No wilds. Last cup wins.", done: Bool.False,
    dice: [], bid: 0, bidder: 0, cursor: 1,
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
        else if bid == 0 { (List.get(mine, 0) ?? 0) }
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
    notice = "P${m.bidder.to_str()} bid ${label(m.bid)}. Saw ${actual.to_str()}. P${loser.to_str()} -1"
    next = { ..m, seat: opener, scores: scores, done: done, notice: notice }
    prepare(if done { next } else { roll(next) })
}

commit : Model, U64 -> Model
commit = |m, bid|
    if bid == 0 and m.bid != 0 { challenge({ ..m, path: "${m.path}10" }) }
    else if bid <= m.bid or bid > total(m) * 6 { m }
    else {
        code = 10 + bid
        prepare({ ..m, path: "${m.path}${code.to_str()}", bid: bid, bidder: m.seat, seat: following(m.scores, m.seat) })
    }

restore_move : Model, U64 -> Model
restore_move = |m, code| if code < 10 { m } else { commit(m, code - 10) }

move : Model, Str -> Model
move = |m, key| {
    limit = total(m) * 6
    step = if key == "w" or key == "s" { 6 } else { 1 }
    if m.bid == limit { m }
    else if key == "a" or key == "s" {
        { ..m, cursor: if m.cursor <= step + m.bid { m.bid + 1 } else { m.cursor - step } }
    }
    else if key == "d" or key == "w" {
        { ..m, cursor: if m.cursor + step > limit { limit } else { m.cursor + step } }
    }
    else { m }
}

## Live points: 100 per die still in your cup, +500 for the last cup.
seat_points : Model, U64 -> U64
seat_points = |m, p| (List.get(m.scores, p - 1) ?? 0) * 100 + (if m.done and (List.get(m.scores, p - 1) ?? 0) > 0 { 500 } else { 0 })

next_match : Model -> Model
next_match = |m| prepare({ ..init(m.seed + 1), humans: m.humans, difficulty: m.difficulty })

update : Model, U64, Str -> Model
update = |m, _pid, raw_key| {
    key = if raw_key == "left" { "a" }
        else if raw_key == "right" { "d" }
        else if raw_key == "up" { "w" }
        else if raw_key == "down" { "s" }
        else if raw_key == "bid" or raw_key == "enter" or raw_key == " " { "x" }
        else if raw_key == "challenge" { "z" }
        else if raw_key == "cpu" { "c" }
        else if raw_key == "auto" { "b" }
        else if raw_key == "humans" { "u" }
        else if raw_key == "level" { "v" }
        else if raw_key == "next" { "n" }
        else { raw_key }
    if key == "reset" { init(m.seed) }
    else if key == "n" and m.done { next_match(m) }
    else if m.done { m }
    else if m.path == "" and key == "u" { prepare({ ..m, humans: m.humans % 4 + 1 }) }
    else if m.path == "" and key == "v" { { ..m, difficulty: m.difficulty % 3 + 1 } }
    else if (cpu(m) and key != "c") or (!cpu(m) and key == "c") { m }
    else if key == "c" or key == "b" { commit(m, policy(cup(m, m.seat), total(m), m.bid, m.difficulty)) }
    else if m.cursor == 0 { if key == "x" { position(m, 11 + m.bid) } else { m } }
    else if key == "x" { commit(m, m.cursor) }
    else if key == "z" { commit(m, 0) }
    else { move(m, key) }
}

view : Model -> Str
view = |m| {
    header = "SUMMIT BLUFF  ${total(m).to_str()} dice"
    bid = if m.bid == 0 { "none" } else { "P${m.bidder.to_str()}  ${label(m.bid)}" }
    mine =
        if m.cursor == 0 { "hidden" }
        else { Str.join_with(List.map(cup(m, m.seat), |n| char_at("-123456", n)), " ") }
    raise = if m.cursor == 0 or m.cursor > total(m) * 6 { "-" } else { label(m.cursor) }
    hint =
        if m.done { "Last cup standing  [Next N] [Reset]  N rematch on the next seed" }
        else if cpu(m) { "Cup covered  [CPU C]" }
        else if m.cursor == 0 { "Pass to P${m.seat.to_str()}   [Reveal X]" }
        else if m.bid == total(m) * 6 { "[Challenge Z] the maximum" }
        else { "[< -1] [> +1] [^ +6] [v -6] [Bid X] [Challenge Z] [Auto B]\nA/D +/-1  W/S +/-6  X bid  Z challenge" }
    feedback =
        if m.done or m.cursor == 0 or m.bid == 0 { "" }
        else {
            have = count(cup(m, m.seat), pip(m.bid))
            need = quantity(m.bid)
            if have >= need { "\nYour cup alone covers the bid: challenging loses a die." }
            else if need > have + (total(m) - List.len(cup(m, m.seat))) { "\nDANGER for the bidder: that bid cannot be true. Challenge wins." }
            else { "\nYour cup has ${have.to_str()} of the bid face; ${need.to_str()} needed in total." }
        }
    score_line = Str.join_with(List.map(seats, |p| "P${p.to_str()} ${seat_points(m, p).to_str()}"), "   ")
    "${header}\n${standings(m)}\nScore  ${score_line}\nBid  ${bid}\nCup  ${mine}\nRaise  ${raise}\n${m.notice}${feedback}\n${hint}\n${settings(m)}"
}

# At most 11 challenges and six times (12 + 11 + ... + 2) raises.
# Two digits per action and 17 header bytes give a hard 963-byte cap.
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
    if m.done { "${outcome(m)}  /  reset to replay" }
    else if cpu(m) { "P${m.seat.to_str()} CPU  /  C advance" }
    else if m.path == "" { "U humans ${m.humans.to_str()}  V ${level}  B auto" }
    else { "P${m.seat.to_str()} to play  /  B auto" }
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

records : Model -> Str
records = |m| {
    phase = outcome(m)
    score = high(m.scores).to_str()
    automatic = if cpu(m) { "true" } else { "false" }
    summary = "Summit Bluff ${phase}, ${standings(m)}"
    result = "{\"app_id\":\"summit-bluff\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score},\"outcome\":\"${phase}\",\"summary\":\"${summary}\"}"
    points = "\"p1\":${(List.get(m.scores, 0) ?? 0).to_str()},\"p2\":${(List.get(m.scores, 1) ?? 0).to_str()},\"p3\":${(List.get(m.scores, 2) ?? 0).to_str()},\"p4\":${(List.get(m.scores, 3) ?? 0).to_str()}"
    "{${points},\"score_p1\":${seat_points(m, 1).to_str()},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${automatic},\"score\":${score},\"app_result\":${result}}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |acc, b| update(acc, 1, b))

# Recompute scores and secret information from the initial seed. Reject
# noncanonical, invalid or trailing actions by exact round-trip equality.
snapshot : Model -> Str
snapshot = |m| {
    seed = m.seed + 10000000000
    "S4${seed.to_str()}${m.humans.to_str()}${m.difficulty.to_str()}${(10 + m.cursor).to_str()}${m.path}"
}

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    if n < 17 or n > 963 or n % 2 == 0 { init(0) }
    else {
        seed = number(bytes, 2, 11)
        humans = number(bytes, 13, 1)
        difficulty = number(bytes, 14, 1)
        if seed < 10000000000 or humans < 1 or humans > 4 or difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            start = init(seed - 10000000000)
            ready = { ..start, humans: humans, difficulty: difficulty }
            base = prepare(ready)
            steps = List.map_with_index(List.repeat("", (n - 17) / 2), |_v, i| i)
            replay = List.fold(steps, base, |m, i| {
                code = number(bytes, 17 + i * 2, 2)
                if m.done { m }
                else if cpu(m) { update(m, 1, "c") }
                else { restore_move(m, code) }
            })
            candidate = position(replay, number(bytes, 15, 2))
            if snapshot(candidate) == s { candidate } else { init(0) }
        }
    }
}

# Oracles: user setup cycles, ABI projections and denial of invalid moves.
expect play(init(3), "uuuuvvv?c") == init(3)
expect play(init(3), "uuvv").humans == 3 and play(init(3), "uuvv").difficulty == 1
expect restore(snapshot(play(init(3), "uuvv"))) == play(init(3), "uuvv")
expect restore("bad") == init(0) and restore("XK1000000000012") == init(0)
expect update(init(10), 1, "tick") == init(10)
expect layout(init(4), 320, 480) == view(init(4)) and Str.contains(wants(init(4)), "subscribe")
expect Str.contains(records(init(3)), "\"cpu\":false") and Str.contains(records(init(3)), "\"humans\":1")
expect outcome({ ..init(4), done: Bool.True, scores: [2, 4, 4, 1] }) == "draw"
expect outcome({ ..init(4), done: Bool.True, scores: [2, 3, 4, 1] }) == "p3"

# Oracles: monotone bid ordering, hidden hands and challenge resolution.
expect label(1) == "1 x 1" and label(6) == "1 x 6" and label(7) == "2 x 1" and label(72) == "12 x 6"
expect List.all(init(1).dice, |die| die >= 1 and die <= 6) and List.len(init(1).dice) == 12
expect play(init(2), "azs") == init(2) and play(init(2), "wwasd").cursor == 7
expect play(init(2), "wwwwwwwwwwww").cursor == 72 and following([1, 0, 1, 0], 3) == 1
expect {
    first = play(init(9), "uuu")
    open = play(first, "xdw")
    second = play(open, "x")
    Str.contains(view(first), "Cup  hidden") and Str.contains(view(open), "Raise  2 x 2") and
        restore(snapshot(open)) == open and Str.contains(view(second), "Cup  hidden") and
        play(second, "adzcuv") == second and play(second, "xs").cursor == 9 and restore(snapshot(second)) == second
}
expect {
    start = { ..init(3), dice: List.repeat(4, 12) }
    correct = challenge(commit(start, 4))
    false_bid = challenge(commit(start, 3))
    correct.scores == [3, 2, 3, 3] and correct.seat == 2 and false_bid.scores == [2, 3, 3, 3] and
        false_bid.bid == 0 and false_bid.seat == 1 and Str.contains(correct.notice, "Saw 12")
}
expect {
    start = { ..init(0), dice: List.repeat(2, 12), scores: [1, 0, 1, 0], humans: 4 }
    highest = play(start, "wwx")
    loser = play(highest, "xz")
    highest.bid == 12 and highest.seat == 3 and play(highest, "xxd").cursor == 13 and
        loser.done and outcome(loser) == "p3" and loser.scores == [0, 0, 1, 0] and
        count(cup(loser, 1), 2) == 0 and count(cup(loser, 3), 2) == 1
}
expect {
    midway = play(init(3), "dx")
    cpu(midway) and Str.contains(records(midway), "\"cpu\":true") and play(midway, "bxdzuv") == midway and
        restore(snapshot(midway)) == midway and commit(midway, 2) == midway and commit(midway, 73) == midway
}
expect policy([6, 6, 6], 12, 0, 1) == 1 and policy([6, 6, 6], 12, 0, 2) == 6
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
finish = List.fold(List.repeat("", 473), play(init(2147483645), "v"), |m, _v| update(m, 1, if cpu(m) { "c" } else { "b" }))
expect finish.done and !cpu(finish) and outcome(finish) != "in_progress" and outcome(finish) != "draw"
expect List.len(List.keep_if(finish.scores, |n| n != 0)) == 1 and total(finish) <= 3
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}11") == init(0)
expect play(finish, "acedvxzb") == finish and update(finish, 1, "reset") == init(2147483645)
expect Str.contains(view(finish), "Last cup") and Str.contains(records(finish), "summit-bluff")

# Buttons/aliases, live points, cup feedback and next rematch.
expect Str.contains(view(init(3)), "[Bid X]") and Str.contains(view(init(3)), "Score  P1 300")
expect update(init(2), 1, "right").cursor == 2 and update(init(3), 1, "level").difficulty == 3
expect seat_points(finish, 1) + seat_points(finish, 2) + seat_points(finish, 3) + seat_points(finish, 4) >= 500
expect {
    rematch = update(finish, 1, "next")
    !rematch.done and rematch.seed == 0 and rematch.difficulty == finish.difficulty
}
expect {
    start = { ..init(3), dice: List.repeat(4, 12), humans: 4 }
    raised = play(commit(start, 4), "x")
    Str.contains(view(raised), "covers the bid")
}
