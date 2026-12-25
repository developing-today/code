# Eight rounds for each of four seats. Five dice, the first roll and up
# to two re-rolls holding any dice, then the hand stands as a poker hand.
import lib.RocText
import rng.Rng
import kit.Tape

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

put : List(U64), U64, U64 -> List(U64)
put = |items, i, n| match List.set(items, i, n) {
    Ok(changed) => changed
    Err(_) => items
}

number : List(U8), U64, U64 -> U64
number = |bytes, start, len| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: start, len: len }))) {
    Ok(n) => n
    Err(_) => 0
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
bit = |i| (List.get([1, 2, 4, 8, 16], i) ?? 0)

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
    straight = distinct == 5 and ((List.get(freq, 0) ?? 0) == 0 or (List.get(freq, 5) ?? 0) == 0)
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
points = |c| (List.get([0, 2, 4, 6, 8, 10, 14, 20], c) ?? 0)

# Each unheld die is one Park-Miller draw, so every face is equally likely.
# Held dice never consume a draw.
roll : Model, U64 -> Model
roll = |m, mask| {
    initial = { rng: m.rng, dice: [] }
    drawn = List.fold(slots, initial, |prev, i| {
        if marked(mask, i) { { ..prev, dice: List.append(prev.dice, (List.get(m.dice, i) ?? 0)) } }
        else {
            sample_die = Rng.park_miller_sample(prev.rng, 6)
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
    scores = put(m.scores, seat, (List.get(m.scores, seat) ?? 0) + gain)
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
        die = (List.get(dice, i) ?? 0)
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
            if count(m.dice, (List.get(m.dice, i) ?? 0)) >= 2 { { mask: acc.mask + bit(i), any: Bool.True } } else { acc }
        })
        if held.any { held.mask }
        else {
            first = List.fold(slots, 5, |found, i| if found == 5 and (List.get(m.dice, i) ?? 0) == best { i } else { found })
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

# Hint applies the computer plan to the hold mask for a human who can
# still re-roll, and names the held dice by their 1-based positions.
hint_move : Model -> Model
hint_move = |m|
    if m.done or cpu(m) or m.rolls == 0 or m.rolls >= 3 {
        m
    } else {
        mask = plan(m)
        held = Str.join_with(List.map(List.keep_if(slots, |i| marked(mask, i)), |i| (i + 1).to_str()), ", ")
        { ..m, mask: mask, notice: "Hint: hold dice ${held}" }
    }

# Advance plays a whole computer turn: auto decisions until the seat
# changes or the match ends. Four decisions always suffice (three rolls
# and a stand); the fold is bounded at six regardless. The single-step
# "c" key stays as it was, since restore replays one decision per code.
advance_cpu : Model -> Model
advance_cpu = |m|
    if !cpu(m) {
        m
    } else {
        List.fold(List.repeat("", 6), m, |acc, _v|
            if cpu(acc) and acc.seat == m.seat { auto_move(acc) } else { acc })
    }

update : Model, U64, Str -> Model
update = |m, _pid, key| {
    cmd = match key {
        "roll" => "x"
        "stand" => "f"
        "hold" => "z"
        "left" => "a"
        "right" => "d"
        "auto" => "b"
        "humans" => "u"
        "level" => "v"
        "difficulty" => "v"
        _ => key
    }
    if cmd == "reset" { init(m.seed) }
    else if cmd == "next" {
        if m.done { { ..init(m.seed + 1), humans: m.humans, difficulty: m.difficulty } } else { m }
    }
    else if m.done { m }
    else if cmd == "hint" { hint_move(m) }
    else if cmd == "advance" or cmd == "cpu" { advance_cpu(m) }
    else if m.path == "" and cmd == "u" { { ..m, humans: m.humans % 4 + 1 } }
    else if m.path == "" and cmd == "v" { { ..m, difficulty: m.difficulty % 3 + 1 } }
    else if cpu(m) { if cmd == "c" { auto_move(m) } else { m } }
    else if cmd == "b" { auto_move(m) }
    else if cmd == "x" and m.rolls < 3 and m.mask != 31 { roll(m, m.mask) }
    else if m.rolls == 0 { m }
    else if cmd == "f" { stand(m) }
    else if cmd == "a" { { ..m, cursor: (m.cursor + 4) % 5 } }
    else if cmd == "d" { { ..m, cursor: (m.cursor + 1) % 5 } }
    else if cmd == "z" and m.rolls < 3 { { ..m, mask: toggle(m.mask, m.cursor) } }
    else { m }
}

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

leader_line : Model -> Str
leader_line = |m| {
    best = high(m.scores)
    leaders = List.keep_if(seats, |p| (List.get(m.scores, p - 1) ?? 0) == best)
    names = Str.join_with(List.map(leaders, |p| "P${p.to_str()}"), ", ")
    mine = (List.get(m.scores, m.seat - 1) ?? 0)
    if best == 0 { "Leader: all tied at 0" }
    else if mine == best { "Leader: ${names} at ${best.to_str()}  /  P${m.seat.to_str()} is leading" }
    else { "Leader: ${names} at ${best.to_str()}  /  P${m.seat.to_str()} is ${(best - mine).to_str()} behind" }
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
    buttons =
        if m.done { "[Roll] [Hold] [Stand] [Hint] [Auto] [Advance CPU] [Next match]" }
        else { "[Roll] [Hold] [Stand] [Hint] [Auto] [Advance CPU]" }
    "${title}\n${standings(m)}\n${leader_line(m)}\nDice  ${dice}\nHolds  ${holds}\n${line}\n${preview}\n${m.notice}\n${hint}\n${settings(m)}\n${buttons}"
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
    totals = "\"p1\":${(List.get(m.scores, 0) ?? 0).to_str()},\"p2\":${(List.get(m.scores, 1) ?? 0).to_str()},\"p3\":${(List.get(m.scores, 2) ?? 0).to_str()},\"p4\":${(List.get(m.scores, 3) ?? 0).to_str()}"
    "{${totals},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"turns\":${m.turn.to_str()},\"cpu\":${automatic},\"score\":${score},\"app_result\":${result}}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |acc, b| update(acc, 1, b))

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
        held.rolls == 2 and held.mask == 5 and (List.get(held.dice, 0) ?? 0) == (List.get(first.dice, 0) ?? 0) and
        (List.get(held.dice, 2) ?? 0) == (List.get(first.dice, 2) ?? 0) and Str.contains(view(play(init(11), "xzddz")), "Holds  H . H . .")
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

# Word commands, hint, advance, next match, and the button/leader lines.
expect {
    words = List.fold(
        ["humans", "humans", "level", "roll", "right", "right", "hold", "left", "hold", "roll", "stand"],
        init(11),
        |m, c| update(m, 1, c)
    )
    words == play(init(11), "uuvxddzazxf")
        and update(init(11), 1, "auto") == update(init(11), 1, "b")
        and update(init(11), 1, "difficulty") == update(init(11), 1, "level")
}
expect {
    rolled = play(init(11), "x")
    hinted = update(rolled, 1, "hint")
    hinted.mask == plan(rolled) and Str.contains(hinted.notice, "Hint: hold dice")
        and hinted.dice == rolled.dice and hinted.rolls == rolled.rolls
        and update(init(11), 1, "hint") == init(11)
}
expect {
    stood = play(init(11), "xf")
    advanced = update(stood, 1, "advance")
    cpu(stood) and (advanced.seat != stood.seat or advanced.done) and advanced.rolls == 0
        and update(stood, 1, "cpu") == advanced
        and update(init(11), 1, "advance") == init(11)
}
expect {
    done_game = { ..init(41), humans: 3, difficulty: 1, done: Bool.True }
    nxt = update(done_game, 1, "next")
    nxt.seed == 42 and nxt.humans == 3 and nxt.difficulty == 1 and !nxt.done
        and nxt.turn == 0 and nxt.scores == [0, 0, 0, 0]
        and update(init(41), 1, "next") == init(41)
        and update(finish.m, 1, "next").humans == finish.m.humans
        and update(finish.m, 1, "next").difficulty == finish.m.difficulty
        and !update(finish.m, 1, "next").done
}
expect Str.contains(view(init(1)), "[Roll] [Hold] [Stand] [Hint] [Auto] [Advance CPU]")
    and Str.contains(view(init(1)), "Leader:")
    and Str.contains(view(finish.m), "[Next match]")
