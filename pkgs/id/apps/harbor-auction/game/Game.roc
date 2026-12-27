# Four-seat sealed-bid cargo auction. Players spend the same 13 ranks.
# Only completed rounds become public. A tied high bid carries the prize.
import lib.RocText
import rng.Rng
import kit.Tape

Model : {
    seed : U64, rng : U64, humans : U64, difficulty : U64, seat : U64,
    scores : List(U64), path : Str, notice : Str, done : Bool,
    prizes : List(U64), spent : List(U64), carry : U64, cursor : U64,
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

Deck : { cards : List(U64), rng : U64 }
shuffle : List(U64), U64 -> Deck
shuffle = |cards, rng| {
    order = List.map_with_index(cards, |_v, i| List.len(cards) - 1 - i)
    List.fold(order, { cards: cards, rng: rng }, |prev, i| {
        pick = Rng.park_miller_sample(prev.rng, i + 1)
        j = pick.index
        swapped = put(put(prev.cards, i, (List.get(prev.cards, j) ?? 0)), j, (List.get(prev.cards, i) ?? 0))
        { cards: swapped, rng: pick.rng }
    })
}

ranks : List(U64)
ranks = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]

init : U64 -> Model
init = |seed| {
    deck = shuffle(ranks, seed % 2147483646 + 1)
    {
        seed: seed % 2147483646, rng: deck.rng, humans: 1, difficulty: 2, seat: 1,
        scores: [0, 0, 0, 0], path: "", notice: "Highest bid takes the cargo.", done: Bool.False,
        prizes: deck.cards, spent: [], carry: 0, cursor: 1,
    }
}

rounds : Model -> U64
rounds = |m| List.len(m.spent) / 4

prize : Model -> U64
prize = |m| (List.get(m.prizes, rounds(m)) ?? 0)

pot : Model -> U64
pot = |m| m.carry + prize(m)

# Only ranks from earlier, fully revealed rounds enter this calculation.
available : Model, U64 -> List(U64)
available = |m, p| {
    idx = List.map_with_index(List.repeat("", rounds(m)), |_v, i| i * 4 + p - 1)
    List.keep_if(ranks, |r| !List.any(idx, |j| (List.get(m.spent, j) ?? 0) == r))
}

# Cursor zero covers every pass between people, including the first bid.
prepare : Model -> Model
prepare = |m| { ..m, cursor: if m.done or m.humans > 1 or cpu(m) { 0 } else { 1 } }

position : Model, U64 -> Model
position = |m, code|
    if m.done or cpu(m) or code <= 10 or code > 23 or code > 23 - rounds(m) { m }
    else { { ..m, cursor: code - 10 } }

distance : U64, U64 -> U64
distance = |a, b| if a > b { a - b } else { b - a }

# No access to sealed bids. Different seat offsets keep bot strategies
# from colliding on every bid when the four hands start out identical.
policy : Model -> U64
policy = |m| {
    cards = available(m, m.seat)
    salt = (m.rng + 997 * m.seat + 97 * rounds(m)) % 2147483646 + 1
    pick = Rng.park_miller_sample(salt, List.len(cards))
    if m.difficulty == 1 { (List.get(cards, pick.index) ?? 0) }
    else {
        variation = (m.seat + rounds(m) + pick.rng / 17) % 4
        rivals = List.keep_if(seats, |p| p != m.seat)
        ceiling = high(List.map(rivals, |p| high(available(m, p))))
        target =
            if m.difficulty == 2 { (prize(m) * 2 + 2 * variation) / 3 }
            else if pot(m) >= 10 and high(cards) > ceiling { ceiling + 1 }
            else if pot(m) >= 12 { 13 - variation % 2 }
            else if pot(m) <= 4 { 1 + variation }
            else { pot(m) + variation }
        List.fold(cards, (List.get(cards, 0) ?? 0), |best, rank|
            if distance(rank, target) < distance(best, target) { rank } else { best })
    }
}

glyph : U64 -> Str
glyph = |rank| char_at("-123456789TJQK", rank)

submit : Model, U64 -> Model
submit = |m, rank| {
    code = 10 + rank
    spent = List.append(m.spent, rank)
    next = { ..m, spent: spent, path: "${m.path}${code.to_str()}", seat: m.seat % 4 + 1 }
    if m.seat != 4 { prepare(next) }
    else {
        bids = List.drop_first(spent, rounds(m) * 4)
        top = high(bids)
        leaders = List.keep_if(seats, |p| (List.get(bids, p - 1) ?? 0) == top)
        winner = (List.get(leaders, 0) ?? 0)
        tied = List.len(leaders) != 1
        done = rounds(next) == 13
        value = pot(m)
        scores = if tied { m.scores } else { put(m.scores, winner - 1, (List.get(m.scores, winner - 1) ?? 0) + value) }
        award =
            if !tied { "P${winner.to_str()} +${value.to_str()}" }
            else if done { "Lost at sea ${value.to_str()}" }
            else { "Carry ${value.to_str()}" }
        notice = "P1-P4  ${Str.join_with(List.map(bids, glyph), " ")}   ${award}"
        prepare({ ..next, scores: scores, carry: if tied { value } else { 0 }, notice: notice, done: done })
    }
}

restore_move : Model, U64 -> Model
restore_move = |m, code|
    if code <= 10 or code > 23 { m }
    else if List.any(available(m, m.seat), |r| r == code - 10) { submit(m, code - 10) }
    else { m }

# Word/button aliases canonicalise to the tape keys.
normalize : Str -> Str
normalize = |key|
    if key == "left" { "a" } else if key == "right" { "d" }
    else if key == "bid" or key == "reveal" or key == "play" or key == "enter" { "x" }
    else if key == "auto" { "b" } else if key == "cpu" { "c" }
    else if key == "humans" { "u" } else if key == "level" { "v" }
    else if key == "hint" { "h" } else if key == "next" { "n" }
    else if key == "advance" or key == "run" { "r" }
    else { key }

update : Model, U64, Str -> Model
update = |m, _pid, key| step(m, normalize(key))

## Advance every CPU seat in a row until a human is to bid or the
## auction ends, instead of pressing C once per seat.
run_cpu : Model -> Model
run_cpu = |m| if cpu(m) { run_cpu(submit(m, policy(m))) } else { m }

leader_line : Model -> Str
leader_line = |m| {
    best = high(m.scores)
    leaders = List.keep_if(seats, |p| (List.get(m.scores, p - 1) ?? 0) == best)
    who = if List.len(leaders) > 1 { "tied" } else { "P${(List.get(leaders, 0) ?? 0).to_str()}" }
    left = 13 - rounds(m)
    danger = if m.done { "" }
        else if pot(m) >= 10 { "  DANGER: big pot — a tie carries it all." }
        else if left == 1 { "  DANGER: final cargo." }
        else { "" }
    "Goal: most cargo  Leader ${who} ${best.to_str()}  Rounds left ${left.to_str()}${danger}"
}

step : Model, Str -> Model
step = |m, key|
    if key == "reset" { prepare({ ..init(m.seed), humans: m.humans, difficulty: m.difficulty }) }
    else if key == "r" and cpu(m) { run_cpu(m) }
    else if m.done and key == "n" {
        fresh = init(m.seed + 1)
        prepare({ ..fresh, humans: m.humans, difficulty: m.difficulty })
    }
    else if m.done { m }
    else if m.path == "" and key == "u" { prepare({ ..m, humans: m.humans % 4 + 1 }) }
    else if m.path == "" and key == "v" { { ..m, difficulty: m.difficulty % 3 + 1 } }
    else if cpu(m) { if key == "c" { submit(m, policy(m)) } else { m } }
    else if key == "b" { submit(m, policy(m)) }
    else if key == "h" and m.cursor != 0 {
        # Suggested bid from the public-information policy; only after
        # reveal, so the pass-and-play cover is never bypassed.
        cards = available(m, m.seat)
        index = List.fold(List.map_with_index(cards, |_rank, i| i), 0, |acc, i|
            if (List.get(cards, i) ?? 0) == policy(m) { i } else { acc })
        { ..m, cursor: index + 1 }
    }
    else if m.cursor == 0 { if key == "x" { position(m, 11) } else { m } }
    else if key == "x" { submit(m, (List.get(available(m, m.seat), m.cursor - 1) ?? 0)) }
    else if key == "a" or key == "d" {
        n = 13 - rounds(m)
        index = if key == "a" { (m.cursor + n - 2) % n } else { m.cursor % n }
        { ..m, cursor: index + 1 }
    } else { m }

view : Model -> Str
view = |m| {
    round = if m.done { 13 } else { rounds(m) + 1 }
    header = "HARBOR AUCTION  ${round.to_str()}/13"
    offer =
        if m.done { "All cargo auctioned" }
        else { "Cargo  ${prize(m).to_str()}   Pot  ${pot(m).to_str()}" }
    row =
        if m.done { "Hand  empty" }
        else if m.cursor == 0 { "Hand  hidden" }
        else {
            labels = List.map_with_index(available(m, m.seat), |rank, i|
                if i + 1 == m.cursor { "[${glyph(rank)}]" } else { glyph(rank) })
            "Hand  ${Str.join_with(labels, " ")}"
        }
    hint =
        if m.done { "Tied final cargo is lost." }
        else if cpu(m) { "Bids stay sealed." }
        else if m.cursor == 0 { "Pass to P${m.seat.to_str()}   X reveal" }
        else { "A/D choose  X bid  H hint" }
    "${header}\n${standings(m)}\n${leader_line(m)}\n${offer}\n${row}\n${m.notice}\n${hint}\n${settings(m)}\n[Left] [Right] [Bid] [Hint] [Auto] [Advance] [Next]"
}

# The cursor and each of 52 bids occupy two decimal digits. A turn
# spent changing selection cannot grow the replay log.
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
    if m.done { "${outcome(m)}  /  N next auction  /  reset to replay" }
    else if cpu(m) { "P${m.seat.to_str()} CPU  /  C advance  /  Advance runs all CPU seats" }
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
    summary = "Harbor Auction ${phase}, ${standings(m)}"
    result = "{\"app_id\":\"harbor-auction\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score},\"outcome\":\"${phase}\",\"summary\":\"${summary}\"}"
    points = "\"p1\":${(List.get(m.scores, 0) ?? 0).to_str()},\"p2\":${(List.get(m.scores, 1) ?? 0).to_str()},\"p3\":${(List.get(m.scores, 2) ?? 0).to_str()},\"p4\":${(List.get(m.scores, 3) ?? 0).to_str()}"
    "{${points},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${automatic},\"score\":${score},\"app_result\":${result}}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |acc, b| update(acc, 1, b))

# Recompute scores and secret information from the initial seed. Reject
# noncanonical, invalid or trailing actions by exact round-trip equality.
snapshot : Model -> Str
snapshot = |m| {
    seed = m.seed + 10000000000
    "H4${seed.to_str()}${m.humans.to_str()}${m.difficulty.to_str()}${(10 + m.cursor).to_str()}${m.path}"
}

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    if n < 17 or n > 121 or n % 2 == 0 { init(0) }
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

# Oracles: each prize occurs once and no rank can be spent twice.
expect List.all(ranks, |r| List.len(List.keep_if(init(11).prizes, |v| r == v)) == 1)
expect play(init(5), "ad") == init(5) and play(init(5), "a").cursor == 13
expect Str.contains(view(init(1)), "Hand  [1] 2") and Str.contains(view(play(init(1), "u")), "Hand  hidden")
expect {
    turn = play(init(5), "uuu")
    first = play(turn, "xax")
    sealed = play(turn, "xx")
    first.seat == 2 and first.cursor == 0 and first.spent == [13] and
        view(first) == view(sealed) and records(first) == records(sealed) and
        policy(first) == policy(sealed) and play(first, "adcv") == first and restore(snapshot(first)) == first
}
expect {
    start = prepare({ ..init(0), prizes: ranks, humans: 4 })
    opening = play(start, "xxxxxxx")
    tied = play(opening, "x")
    resolved = play(tied, "xaxxxxxxx")
    tied.scores == [0, 0, 0, 0] and tied.carry == 1 and pot(tied) == 3 and
        resolved.scores == [3, 0, 0, 0] and resolved.carry == 0 and
        available(resolved, 1) == [2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] and
        restore_move(resolved, 23) == resolved
}
expect {
    first = play(init(7), "dx")
    partial = play(init(9), "uuxdd")
    cpu(first) and play(first, "axuvb") == first and Str.contains(records(first), "\"cpu\":true") and
        restore(snapshot(partial)) == partial and restore(snapshot(first)) == first
}
expect {
    all_ties = List.fold(List.repeat("", 52), play(init(9), "uuu"), |m, _v| play(m, "xx"))
    all_ties.done and outcome(all_ties) == "draw" and all_ties.carry == 91 and high(all_ties.scores) == 0
}

# Prize conservation includes unawarded final cargo.
finish = List.fold(List.repeat("", 52), play(init(2147483645), "v"), |m, _v| update(m, 1, if cpu(m) { "c" } else { "b" }))
expect finish.done and rounds(finish) == 13 and !cpu(finish) and outcome(finish) != "in_progress"
expect List.all(seats, |p| List.is_empty(available(finish, p)))
expect List.fold(finish.scores, finish.carry, |a, n| a + n) == 91 and List.len(Str.to_utf8(snapshot(finish))) == 121
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}11") == init(0)
expect play(finish, "acedvxzb") == finish and update(finish, 1, "reset") == { ..init(2147483645), difficulty: 3 }
expect Str.contains(view(finish), "All cargo") and Str.contains(records(finish), "harbor-auction")
expect List.all([1, 2, 3], |level| List.any(ranks, |r| policy({ ..init(1), difficulty: level }) == r))

# Lane SA: aliases, post-reveal hint suggests the policy bid, next auction.
expect update(init(5), 1, "right") == update(init(5), 1, "d")
    and (List.get(available(init(5), 1), update(init(5), 1, "hint").cursor - 1) ?? 0) == policy(init(5))
    and update({ ..init(5), cursor: 0 }, 1, "hint").cursor == 0
    and Str.contains(view(init(5)), "[Bid] [Hint]")
    and update({ ..init(5), done: Bool.True, humans: 2 }, 1, "next").seed == 6
    and update({ ..init(5), done: Bool.True, humans: 2 }, 1, "next").humans == 2

# Lane UB: reset keeps setup, Advance runs CPU seats, leader/danger line.
expect {
    setup = play(init(3), "uuv")
    reset_game = update(setup, 1, "reset")
    setup.humans == 3 and reset_game.humans == 3
        and reset_game.difficulty == setup.difficulty and reset_game.seed == 3
}
expect {
    after_human = play(init(7), "dx")
    advanced = update(after_human, 1, "advance")
    cpu(after_human) and advanced.seat == 1 and rounds(advanced) == 1
        and restore(snapshot(advanced)) == advanced
        and update(init(7), 1, "advance") == init(7)
}
expect Str.contains(view(init(1)), "Goal: most cargo")
    and Str.contains(view(init(1)), "[Advance]")
    and Str.contains(view({ ..init(1), carry: 9 }), "DANGER: big pot")
