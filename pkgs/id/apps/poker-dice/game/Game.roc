# Eight rounds for each of four seats. Five dice, the first roll and up
# to two re-rolls holding any dice, then the hand stands as a poker hand.
Model : {
    seed : U64, rng : U64, humans : U64, difficulty : U64, seat : U64,
    scores : List(U64), path : Str, notice : Str, done : Bool,
    dice : List(U64), rolls : U64, mask : U64, cursor : U64, turn : U64,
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

rounds : U64
rounds = 8

last_turn : U64
last_turn = rounds * 4 - 1

at : List(U64), U64 -> U64
at = |items, i| match List.get(items, i) {
    Ok(n) => n
    Err(_) => 0
}

put : List(U64), U64, U64 -> List(U64)
put = |items, i, n| match List.set(items, i, n) {
    Ok(changed) => changed
    Err(_) => items
}

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

number : List(U8), U64, U64 -> U64
number = |bytes, start, len| match U64.from_str(as_text(List.sublist(bytes, { start: start, len: len }))) {
    Ok(n) => n
    Err(_) => 0
}

# Park-Miller states 1..2147483646. Reject the short last block so every
# face is equally likely. Held dice never consume a draw.
Draw : { rng : U64, index : U64 }
sample : U64, U64 -> Draw
sample = |rng, width| {
    next = (rng * 48271) % 2147483647
    raw = next - 1
    if raw >= 2147483646 - (2147483646 % width) {
        sample(next, width)
    } else { { rng: next, index: raw % width } }
}

faces : List(U64)
faces = [1, 2, 3, 4, 5, 6]

slots : List(U64)
slots = [0, 1, 2, 3, 4]

init : U64 -> Model
init = |seed| {
    seed: seed % 2147483646, rng: seed % 2147483646 + 1, humans: 1, difficulty: 2, seat: 1,
    scores: [0, 0, 0, 0], path: "", notice: "Eight hands each. Best total wins.", done: Bool.False,
    dice: [], rolls: 0, mask: 0, cursor: 0, turn: 0,
}

bit : U64 -> U64
bit = |i| at([1, 2, 4, 8, 16], i)

marked : U64, U64 -> Bool
marked = |mask, i| (mask / bit(i)) % 2 == 1

toggle : U64, U64 -> U64
toggle = |mask, i| if marked(mask, i) { mask - bit(i) } else { mask + bit(i) }

count : List(U64), U64 -> U64
count = |dice, value| List.len(List.keep_if(dice, |die| die == value))

high : List(U64) -> U64
high = |values| List.fold(values, 0, |a, b| if a > b { a } else { b })

# Hands from 0, no pattern, to 7, five of a kind. A straight is 1-5 or 2-6.
category : List(U64) -> U64
category = |dice| {
    freq = List.map(faces, |f| count(dice, f))
    top = high(freq)
    pairs = List.len(List.keep_if(freq, |n| n == 2))
    distinct = List.len(List.keep_if(freq, |n| n > 0))
    straight = distinct == 5 and (at(freq, 0) == 0 or at(freq, 5) == 0)
    if List.len(dice) != 5 { 0 }
    else if top == 5 { 7 }
    else if top == 4 { 6 }
    else if top == 3 and pairs == 1 { 5 }
    else if straight { 4 }
    else if top == 3 { 3 }
    else if pairs == 2 { 2 }
    else if pairs == 1 { 1 }
    else { 0 }
}

hand_name : U64 -> Str
hand_name = |c| match List.get(["Bust", "One Pair", "Two Pair", "Three of a Kind", "Straight", "Full House", "Four of a Kind", "Five of a Kind"], c) {
    Ok(label) => label
    Err(_) => ""
}

points : U64 -> U64
points = |c| at([0, 2, 4, 6, 8, 10, 14, 20], c)

roll : Model, U64 -> Model
roll = |m, mask| {
    initial = { rng: m.rng, dice: [] }
    drawn = List.fold(slots, initial, |prev, i| {
        if marked(mask, i) { { ..prev, dice: List.append(prev.dice, at(m.dice, i)) } }
        else {
            sample_die = sample(prev.rng, 6)
            { rng: sample_die.rng, dice: List.append(prev.dice, sample_die.index + 1) }
        }
    })
    code = 10 + mask
    {
        ..m, dice: drawn.dice, rng: drawn.rng, mask: mask, rolls: m.rolls + 1,
        cursor: 0, path: "${m.path}${code.to_str()}",
    }
}

stand : Model -> Model
stand = |m| {
    hand = category(m.dice)
    gain = points(hand)
    seat = m.seat - 1
    scores = put(m.scores, seat, at(m.scores, seat) + gain)
    finished = m.turn == last_turn
    notice = "P${m.seat.to_str()}  ${hand_name(hand)} +${gain.to_str()}"
    {
        ..m, done: finished, scores: scores, notice: notice, turn: m.turn + 1,
        seat: if finished { m.seat } else { m.seat % 4 + 1 }, path: "${m.path}42",
        dice: [], mask: 0, cursor: 0, rolls: 0,
    }
}

# Codes 10 to 41 roll with a hold mask, and 42 stands. A first roll holds
# nothing. Cursor moves and unrolled holds never reach the tape.
restore_move : Model, U64 -> Model
restore_move = |m, code|
    if code >= 10 and code <= 40 and m.rolls < 3 and (m.rolls != 0 or code == 10) { roll(m, code - 10) }
    else if code == 42 and m.rolls > 0 { stand(m) }
    else { m }

position : Model, U64, U64 -> Model
position = |m, locks, cursor|
    if m.done or cpu(m) or m.rolls == 0 or locks < 10 or locks > 41 or cursor > 4 { m }
    else if m.rolls == 3 { { ..m, cursor: cursor } }
    else { { ..m, mask: locks - 10, cursor: cursor } }

# One die of each face in the better straight window, if four are there.
straight_draw : List(U64) -> U64
straight_draw = |dice| {
    low = List.len(List.keep_if([1, 2, 3, 4, 5], |f| count(dice, f) > 0))
    upper = List.len(List.keep_if([2, 3, 4, 5, 6], |f| count(dice, f) > 0))
    skip = if low >= upper { 6 } else { 1 }
    held = List.fold(slots, { mask: 0, seen: [] }, |acc, i| {
        die = at(dice, i)
        if die == skip or List.any(acc.seen, |s| s == die) { acc }
        else { { mask: acc.mask + bit(i), seen: List.append(acc.seen, die) } }
    })
    if high([low, upper]) >= 4 { held.mask } else { 0 }
}

# Normal keeps every repeated face, or the highest die with none. Hard
# also chases a straight when it holds no three of a kind.
plan : Model -> U64
plan = |m| {
    freq = List.map(faces, |f| count(m.dice, f))
    top = high(freq)
    best = List.fold(m.dice, 0, |a, b| if b > a { b } else { a })
    draw = straight_draw(m.dice)
    if m.difficulty == 3 and top < 3 and category(m.dice) < 2 and draw != 0 { draw }
    else {
        held = List.fold(slots, { mask: 0, any: Bool.False }, |acc, i| {
            if count(m.dice, at(m.dice, i)) >= 2 { { mask: acc.mask + bit(i), any: Bool.True } } else { acc }
        })
        if held.any { held.mask }
        else {
            first = List.fold(slots, 5, |found, i| if found == 5 and at(m.dice, i) == best { i } else { found })
            bit(first)
        }
    }
}

auto_move : Model -> Model
auto_move = |m|
    if m.rolls == 0 { roll(m, 0) }
    else if m.difficulty == 1 or m.rolls == 3 or category(m.dice) >= 4 { stand(m) }
    else {
        mask = plan(m)
        if mask == 31 { stand(m) } else { roll(m, mask) }
    }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.done { m }
    else if m.path == "" and key == "u" { { ..m, humans: m.humans % 4 + 1 } }
    else if m.path == "" and key == "v" { { ..m, difficulty: m.difficulty % 3 + 1 } }
    else if cpu(m) { if key == "c" { auto_move(m) } else { m } }
    else if key == "b" { auto_move(m) }
    else if key == "x" and m.rolls < 3 and m.mask != 31 { roll(m, m.mask) }
    else if m.rolls == 0 { m }
    else if key == "f" { stand(m) }
    else if key == "a" { { ..m, cursor: (m.cursor + 4) % 5 } }
    else if key == "d" { { ..m, cursor: (m.cursor + 1) % 5 } }
    else if key == "z" and m.rolls < 3 { { ..m, mask: toggle(m.mask, m.cursor) } }
    else { m }

outcome : Model -> Str
outcome = |m|
    if !m.done { "in_progress" }
    else {
        best = high(m.scores)
        leaders = List.keep_if(seats, |p| at(m.scores, p - 1) == best)
        if List.len(leaders) > 1 { "draw" } else { "p${at(leaders, 0).to_str()}" }
    }

cpu : Model -> Bool
cpu = |m| !m.done and m.seat > m.humans

standings : Model -> Str
standings = |m| Str.join_with(List.map(seats, |p| {
    who = if p > m.humans { "C" } else { "P" }
    "${who}${p.to_str()} ${at(m.scores, p - 1).to_str()}"
}), "   ")

settings : Model -> Str
settings = |m| {
    level = if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }
    if m.done { "${outcome(m)}  /  reset to replay" }
    else if cpu(m) { "P${m.seat.to_str()} CPU  /  C advance" }
    else if m.path == "" { "U humans ${m.humans.to_str()}  V ${level}  B auto" }
    else { "P${m.seat.to_str()} to play  /  B auto" }
}

view : Model -> Str
view = |m| {
    round = if m.done { rounds } else { m.turn / 4 + 1 }
    title = "POKER DICE  ${round.to_str()}/8"
    dice = if m.rolls == 0 { "- - - - -" } else { Str.join_with(List.map(m.dice, |die| die.to_str()), " ") }
    holds = Str.join_with(List.map(slots, |i| if marked(m.mask, i) { "H" } else { "." }), " ")
    line = "Die  ${(m.cursor + 1).to_str()}   Rolls  ${m.rolls.to_str()}/3"
    hand = category(m.dice)
    preview =
        if m.done { "All hands played" }
        else if m.rolls == 0 { "X roll  /  2 re-rolls per hand" }
        else { "${hand_name(hand)} +${points(hand).to_str()}   F stand" }
    hint =
        if m.done { "Final scores" }
        else if m.rolls == 3 or m.mask == 31 { "F stands on this hand" }
        else if m.rolls == 0 { "X roll all five dice" }
        else { "A/D die  Z hold  X re-roll" }
    "${title}\n${standings(m)}\nDice  ${dice}\nHolds  ${holds}\n${line}\n${preview}\n${m.notice}\n${hint}\n${settings(m)}"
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
    summary = "Poker Dice ${phase}, ${standings(m)}"
    result = "{\"app_id\":\"poker-dice\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score},\"outcome\":\"${phase}\",\"summary\":\"${summary}\"}"
    totals = "\"p1\":${at(m.scores, 0).to_str()},\"p2\":${at(m.scores, 1).to_str()},\"p3\":${at(m.scores, 2).to_str()},\"p4\":${at(m.scores, 3).to_str()}"
    "{${totals},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"turns\":${m.turn.to_str()},\"cpu\":${automatic},\"score\":${score},\"app_result\":${result}}"
}

play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |acc, b| update(acc, 1, as_text([b])))

# The tape keeps only rolls and stands. Restore replays it from the seed,
# so every die and score is recomputed, then demands an exact round trip.
snapshot : Model -> Str
snapshot = |m| {
    seed = m.seed + 10000000000
    "P1${seed.to_str()}${m.humans.to_str()}${m.difficulty.to_str()}${(10 + m.mask).to_str()}${m.cursor.to_str()}${m.path}"
}

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    if n < 18 or n > 18 + 8 * 32 or n % 2 == 1 { init(0) }
    else {
        seed = number(bytes, 2, 11)
        humans = number(bytes, 13, 1)
        difficulty = number(bytes, 14, 1)
        if seed < 10000000000 or humans < 1 or humans > 4 or difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            start = init(seed - 10000000000)
            ready = { ..start, humans: humans, difficulty: difficulty }
            steps = List.map_with_index(List.repeat("", (n - 18) / 2), |_v, i| i)
            replay = List.fold(steps, ready, |m, i| {
                code = number(bytes, 18 + i * 2, 2)
                if m.done { m }
                else if cpu(m) { update(m, 1, "c") }
                else { restore_move(m, code) }
            })
            candidate = position(replay, number(bytes, 15, 2), number(bytes, 17, 1))
            if snapshot(candidate) == s { candidate } else { init(0) }
        }
    }
}

# Hands, setup, holds, the re-roll limit, CPU turns and restore oracles.
expect category([1, 1, 1, 1, 1]) == 7 and category([2, 2, 5, 2, 2]) == 6 and category([3, 6, 3, 6, 3]) == 5
expect category([5, 4, 3, 2, 1]) == 4 and category([2, 3, 4, 5, 6]) == 4 and category([1, 2, 3, 4, 6]) == 0
expect category([4, 4, 1, 4, 2]) == 3 and category([5, 2, 5, 2, 1]) == 2 and category([6, 1, 6, 2, 3]) == 1
expect category([]) == 0 and points(7) == 20 and hand_name(4) == "Straight"
expect {
    base = init(3)
    play(base, "uuuvvv?zfadc") == { ..base, humans: 4, difficulty: 2 }
}
expect restore(snapshot(play(init(3), "uuv"))) == play(init(3), "uuv")
expect restore("bad") == init(0) and restore("P1100000000001229100") == init(0)
expect update(init(10), 1, "tick") == init(10)
expect layout(init(4), 320, 480) == view(init(4)) and Str.contains(wants(init(4)), "subscribe")
expect Str.contains(records(init(3)), "\"cpu\":false") and Str.contains(records(init(3)), "\"humans\":1")
expect {
    base = init(4)
    outcome({ ..base, done: Bool.True, scores: [2, 4, 4, 1] }) == "draw" and
        outcome({ ..base, done: Bool.True, scores: [2, 3, 6, 1] }) == "p3"
}
expect {
    first = play(init(11), "x")
    held = play(init(11), "xzddzx")
    List.len(first.dice) == 5 and List.all(first.dice, |d| d >= 1 and d <= 6) and
        held.rolls == 2 and held.mask == 5 and at(held.dice, 0) == at(first.dice, 0) and
        at(held.dice, 2) == at(first.dice, 2) and Str.contains(view(play(init(11), "xzddz")), "Holds  H . H . .")
}
expect {
    third = play(init(11), "xxx")
    third.rolls == 3 and play(third, "xz") == third and restore(snapshot(third)) == third and
        restore_move(third, 10) == third and Str.contains(view(third), "F stands")
}
expect {
    all = play(init(11), "xzdzdzdzdz")
    all.mask == 31 and play(all, "x") == all and restore(snapshot(all)) == all
}
expect {
    rolled = play(init(11), "x")
    hand = category(rolled.dice)
    stood = play(rolled, "f")
    stood.scores == [points(hand), 0, 0, 0] and stood.seat == 2 and cpu(stood) and stood.rolls == 0 and
        play(stood, "fxbuvz") == stood and restore(snapshot(stood)) == stood and
        Str.contains(records(stood), "\"cpu\":true") and Str.contains(stood.notice, hand_name(hand))
}
expect {
    base = init(0)
    m = { ..base, dice: [6, 2, 6, 3, 2], rolls: 1 }
    plan(m) == 31 - bit(3) and plan({ ..m, dice: [1, 3, 6, 4, 2] }) == bit(2)
}
expect {
    base = init(0)
    m = { ..base, dice: [1, 3, 6, 4, 2], rolls: 1, difficulty: 3 }
    plan(m) == 31 - bit(2) and straight_draw([6, 5, 3, 2, 2]) == 15 and straight_draw([1, 1, 6, 6, 3]) == 0
}
expect {
    base = init(0)
    easy = auto_move({ ..base, dice: [6, 1, 2, 3, 2], rolls: 1, difficulty: 1 })
    easy.scores == [2, 0, 0, 0] and easy.seat == 2
}
expect {
    pos = play(init(7), "xzdd")
    restore(snapshot(pos)) == pos and pos.cursor == 2 and restore("${snapshot(pos)}4") == init(0)
}

# Every seat plays eight hands. Each state on the way restores exactly.
Trail : { m : Model, ok : Bool }
walk : U64, Str -> Trail
walk = |seed, setup| List.fold(List.repeat("", 160), { m: play(init(seed), setup), ok: Bool.True }, |acc, _v| {
    next = update(acc.m, 1, if cpu(acc.m) { "c" } else { "b" })
    { m: next, ok: acc.ok and restore(snapshot(next)) == next }
})

finish = walk(2147483645, "v")
expect finish.ok and finish.m.done and !cpu(finish.m) and finish.m.turn == 32
expect play(finish.m, "wxsdcvbf") == finish.m and update(finish.m, 1, "reset") == init(2147483645)
expect restore("${snapshot(finish.m)}10") == init(0) and outcome(finish.m) != "in_progress"
expect Str.contains(records(finish.m), "poker-dice") and Str.contains(view(finish.m), "Final scores")
expect {
    hotseat = walk(42, "uuuvv")
    hotseat.ok and hotseat.m.done and hotseat.m.humans == 4 and hotseat.m.difficulty == 1 and
        List.all(hotseat.m.scores, |n| n <= 8 * 20)
}
