# Four-seat sealed-bid cargo auction. Players spend the same 13 ranks.
# Only completed rounds become public. A tied high bid carries the prize.
import lib.RocNum
import lib.RocText
import rng.Rng
import kit.Tape
import primitives.Cohort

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
            if RocNum.abs_diff(rank, target) < RocNum.abs_diff(best, target) { rank } else { best })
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

# Word/button aliases canonicalise to the tape keys. Typed commands are
# case-insensitive and ignore spaces, so a button label sent verbatim
# ("Left", "Bid", "Reset"), the text box and the terminal all drive the
# same commands as the single-letter keys.
normalize : Str -> Str
normalize = |raw| {
    clean = RocText.text_of(List.keep_if(
        List.map(Str.to_utf8(raw), |b| if b >= 65 and b <= 90 { b + 32 } else { b }),
        |b| b != 32 and b != 9))
    if clean == "left" or clean == "prev" or clean == "previous" or clean == "<" { "a" }
    else if clean == "right" or clean == ">" { "d" }
    else if clean == "bid" or clean == "reveal" or clean == "play" or clean == "enter"
        or clean == "confirm" or clean == "seal" or clean == "ok" { "x" }
    else if clean == "auto" or clean == "autobid" { "b" }
    else if clean == "cpu" or clean == "step" { "c" }
    else if clean == "humans" or clean == "seats" { "u" }
    else if clean == "level" or clean == "difficulty" { "v" }
    else if clean == "hint" or clean == "suggest" { "h" }
    else if clean == "next" { "n" }
    else if clean == "advance" or clean == "run" { "r" }
    else if clean == "restart" { "reset" }
    else if clean == "help" or clean == "?" or clean == "commands" { "help" }
    else { clean }
}

# A bare rank ("7", "T", "K") selects that card; "bid 13" seals it at
# once. Zero means the token is not a rank command.
rank_token : Str -> U64
rank_token = |key|
    if key == "t" { 10 } else if key == "j" { 11 }
    else if key == "q" { 12 } else if key == "k" { 13 }
    else {
        match U64.from_str(key) {
            Ok(n) => if n >= 1 and n <= 13 { n } else { 0 }
            Err(_) => 0
        }
    }

bid_token : Str -> U64
bid_token = |key| {
    bytes = Str.to_utf8(key)
    if List.len(bytes) >= 4 and List.len(bytes) <= 5
        and char_at(key, 0) == "b" and char_at(key, 1) == "i" and char_at(key, 2) == "d" {
        n = number(bytes, 3, List.len(bytes) - 3)
        if n >= 1 and n <= 13 { n } else { 0 }
    } else { 0 }
}

is_bid_token : Str -> Bool
is_bid_token = |key|
    List.len(Str.to_utf8(key)) >= 4 and char_at(key, 0) == "b"
        and char_at(key, 1) == "i" and char_at(key, 2) == "d"

# Transient feedback. Notices are not part of the snapshot, so a restore
# shows the canonical notice for the replayed position; every other
# field round-trips exactly as before.
# Refusals are labelled ERROR and change nothing but the notice:
# path, spent, scores, cursor and setup all stay exactly as they were.
reject : Model, Str -> Model
reject = |m, msg| { ..m, notice: "ERROR: ${msg}" }

help_text : Str
help_text = "GOAL: most cargo after 13 rounds. Left/Right or a rank (7/T/K) choose, Bid seals it for good, Hint suggests, Auto bids for you, Advance runs CPUs, Humans/Level set up before round 1, Reset replays, Next deals again a level harder (max Hard) after the finish."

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
    runner = List.fold(m.scores, 0, |acc, score| if score < best and score > acc { score } else { acc })
    unawarded = 91 - List.fold(m.scores, 0, |acc, score| acc + score)
    clinched = List.len(leaders) == 1 and best > runner + unawarded
    danger = if m.done { "" }
        else if clinched { "  CLINCHED: the leader cannot be caught." }
        else if pot(m) >= 10 { "  DANGER: big pot — a tie carries it all." }
        else if left == 1 { "  DANGER: final cargo — a tied high bid loses it all." }
        else if left <= 3 { "  DANGER: endgame — thin hands, every pot swings it." }
        else if m.carry > 0 { "  DANGER: carry ${m.carry.to_str()} at stake — another tie carries it again." }
        else { "" }
    "Goal: most cargo  Leader ${who} ${best.to_str()}  Rounds left ${left.to_str()}${danger}"
}

step : Model, Str -> Model
step = |m, key|
    if key == "reset" { prepare({ ..init(m.seed), humans: m.humans, difficulty: m.difficulty }) }
    else if key == "help" { { ..m, notice: help_text } }
    else if m.done {
        if key == "n" {
            fresh = init(m.seed + 1)
            # Next is not flat: same seats, fresh deal, one level harder
            # (capped at Hard), so a won auction escalates the rematch.
            prepare({ ..fresh, humans: m.humans, difficulty: if m.difficulty < 3 { m.difficulty + 1 } else { 3 } })
        } else { reject(m, "Auction over — Next deals a new auction, Reset replays this one.") }
    }
    else if cpu(m) {
        if key == "r" { run_cpu(m) }
        else if key == "c" { submit(m, policy(m)) }
        else { reject(m, "CPU seat bidding — Advance runs the CPU seats; bids stay sealed.") }
    }
    else if m.path == "" and key == "u" { prepare({ ..m, humans: m.humans % 4 + 1 }) }
    else if m.path == "" and key == "v" { { ..m, difficulty: m.difficulty % 3 + 1 } }
    else if key == "u" or key == "v" {
        reject(m, "Setup locked after the first bid — Reset to change humans or level.")
    }
    else if m.cursor == 0 {
        # The cover gates every bid, Auto included: nobody may spend a
        # hidden hand, and Hint never bypasses the pass either.
        if key == "x" { position(m, 11) }
        else { reject(m, "Hand hidden — pass to P${m.seat.to_str()}, then Reveal.") }
    }
    else if key == "b" { submit(m, policy(m)) }
    else if key == "h" {
        # Suggested bid from the public-information policy; only after
        # reveal, so the pass-and-play cover is never bypassed.
        cards = available(m, m.seat)
        suggested = policy(m)
        index = List.fold(List.map_with_index(cards, |_rank, i| i), 0, |acc, i|
            if (List.get(cards, i) ?? 0) == suggested { i } else { acc })
        { ..m, cursor: index + 1,
          notice: "Hint: rank ${suggested.to_str()} suggested — a tied high bid carries the pot." }
    }
    else if key == "x" { submit(m, (List.get(available(m, m.seat), m.cursor - 1) ?? 0)) }
    else if key == "a" or key == "d" {
        n = 13 - rounds(m)
        index = if key == "a" { (m.cursor + n - 2) % n } else { m.cursor % n }
        { ..m, cursor: index + 1 }
    }
    else if rank_token(key) != 0 { choose_rank(m, rank_token(key), Bool.False) }
    else if is_bid_token(key) {
        if bid_token(key) == 0 { reject(m, "Bid a rank from 1 to 13, e.g. bid 13.") }
        else { choose_rank(m, bid_token(key), Bool.True) }
    }
    else if key == "c" or key == "r" { reject(m, "No CPU to advance — it is P${m.seat.to_str()}'s bid.") }
    else if key == "n" { reject(m, "Next unlocks when the auction ends — finish all 13 cargoes.") }
    else { reject(m, "Unknown command — Help lists the controls.") }

# Select a rank by name, or seal it immediately for "bid N". A spent
# rank is refused with feedback instead of silently doing nothing.
choose_rank : Model, U64, Bool -> Model
choose_rank = |m, rank, seal| {
    cards = available(m, m.seat)
    index = List.fold(List.map_with_index(cards, |_r, i| i), 99, |acc, i|
        if (List.get(cards, i) ?? 0) == rank { i } else { acc })
    if index == 99 {
        reject(m, "Rank ${rank.to_str()} already spent — choose from your hand.")
    } else if seal { submit(m, rank) }
    else { { ..m, cursor: index + 1,
             notice: "Selected rank ${rank.to_str()} — Bid seals it, spent for good." } }
}

# Full S-F scale: 38+ is a rout, under 14 means the harbor kept
# almost everything you bid for.
grade : U64 -> Str
grade = |score|
    if score >= 38 { "S" } else if score >= 32 { "A" }
    else if score >= 26 { "B" } else if score >= 20 { "C" }
    else if score >= 14 { "D" } else { "F" }

banner : Model -> Str
banner = |m| {
    best = high(m.scores)
    leaders = List.keep_if(seats, |p| (List.get(m.scores, p - 1) ?? 0) == best)
    winner = (List.get(leaders, 0) ?? 0)
    mine = (List.get(m.scores, 0) ?? 0)
    if List.len(leaders) > 1 { "DRAW — joint leaders at ${best.to_str()} cargo, grade ${grade(best)}" }
    else if m.humans == 1 and winner == 1 {
        "YOU WIN — ${mine.to_str()} cargo, grade ${grade(mine)}"
    } else if m.humans == 1 {
        "GAME OVER — P${winner.to_str()} wins with ${best.to_str()}; you scored ${mine.to_str()}, grade ${grade(mine)}"
    } else { "P${winner.to_str()} WINS — ${best.to_str()} cargo, grade ${grade(best)}" }
}

# Only live controls are advertised: the deck parses this row verbatim
# and every label works exactly as typed.
buttons : Model -> Str
buttons = |m|
    if m.done { "Buttons: [Next] [Reset] [Help]" }
    else if cpu(m) { "Buttons: [Advance] [Reset] [Help]" }
    else if m.cursor == 0 {
        if m.path == "" { "Buttons: [Reveal] [Humans] [Level] [Reset] [Help]" }
        else { "Buttons: [Reveal] [Reset] [Help]" }
    } else if m.path == "" {
        "Buttons: [Left] [Right] [Bid] [Hint] [Auto] [Humans] [Level] [Reset] [Help]"
    } else { "Buttons: [Left] [Right] [Bid] [Hint] [Auto] [Reset] [Help]" }

view : Model -> Str
view = |m| {
    round = if m.done { 13 } else { rounds(m) + 1 }
    phase = if round <= 4 { "Opening" } else if round <= 9 { "Mid-auction" } else { "Endgame" }
    header = "HARBOR AUCTION  ${round.to_str()}/13  ${phase}"
    offer =
        if m.done { "All cargo auctioned — ${banner(m)}" }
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
        if m.done { "Next: new auction, same seats, level up (max Hard).  Reset: replay this deal." }
        else if cpu(m) { "Bids stay sealed — Advance runs every CPU seat." }
        else if m.cursor == 0 { "Pass to P${m.seat.to_str()}   Reveal when ready" }
        else { "Left/Right or rank choose  Bid seals  Hint suggests  Auto bids" }
    "${header}\n${standings(m)}\n${leader_line(m)}\n${offer}\n${row}\n${m.notice}\n${hint}\n${settings(m)}\n${buttons(m)}"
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
    if m.done { "${outcome(m)}  /  Next keeps ${m.humans.to_str()} human(s), level up from ${level} (max Hard)  /  Reset replays" }
    else if cpu(m) { "P${m.seat.to_str()} CPU  /  C advance  /  Advance runs all CPU seats" }
    else if m.path == "" { "U humans ${m.humans.to_str()}  V ${level}  B auto" }
    else { "P${m.seat.to_str()} to play  /  B auto" }
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else { "hard" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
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
expect {
    cycled = play(init(3), "uuuuvvv")
    cycled.humans == 1 and cycled.difficulty == 2 and cycled.path == ""
        and Str.contains(play(cycled, "?c").notice, "No CPU to advance")
}
expect play(init(3), "uuvv").humans == 3 and play(init(3), "uuvv").difficulty == 1
expect restore(snapshot(play(init(3), "uuvv"))) == play(init(3), "uuvv")
expect restore("bad") == init(0) and restore("XK1000000000012") == init(0)
expect update(init(10), 1, "tick").path == ""
    and Str.contains(update(init(10), 1, "tick").notice, "Unknown command")
expect layout(init(4), 320, 480) == view(init(4)) and Str.starts_with(wants(init(4)), "{")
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
        policy(first) == policy(sealed) and play(first, "adcv").spent == first.spent
        and Str.contains(play(first, "adc").notice, "Hand hidden")
        and Str.contains(play(first, "adcv").notice, "Setup locked")
        and restore(snapshot(first)) == { ..first, notice: "Highest bid takes the cargo." }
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
    cpu(first) and play(first, "axuvb").spent == first.spent
        and Str.contains(play(first, "axuvb").notice, "CPU seat") and Str.contains(records(first), "\"cpu\":true") and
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
expect play(finish, "acedvxzb").scores == finish.scores and play(finish, "acedvxzb").path == finish.path
    and Str.contains(play(finish, "acedvxzb").notice, "Auction over") and update(finish, 1, "reset") == { ..init(2147483645), difficulty: 3 }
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
        and update(init(7), 1, "advance").path == ""
        and Str.contains(update(init(7), 1, "advance").notice, "No CPU to advance")
}
expect Str.contains(view(init(1)), "Goal: most cargo")
    and Str.contains(view(play(init(7), "dx")), "Buttons: [Advance] [Reset] [Help]")
    and Str.contains(view({ ..init(1), carry: 9 }), "DANGER: big pot")

# Lane XI: button labels verbatim, case/space-insensitive typed commands.
expect update(init(5), 1, "Left") == update(init(5), 1, "a")
    and update(init(5), 1, "RIGHT") == update(init(5), 1, "d")
    and update(init(5), 1, "Bid") == update(init(5), 1, "x")
    and update(play(init(5), "dx"), 1, " Reset ") == init(5)
    and update(init(5), 1, "Seal") == update(init(5), 1, "x")
    and update(init(5), 1, "Help").path == ""
    and Str.contains(update(init(5), 1, "Help").notice, "GOAL: most cargo")

# Lane XI: no dead advertised buttons; each state advertises only live
# controls, and the cover also gates Auto (nobody spends a hidden hand).
expect Str.contains(view(init(5)), "Buttons: [Left] [Right] [Bid] [Hint] [Auto] [Humans] [Level] [Reset] [Help]")
    and !Str.contains(view(init(5)), "[Advance]") and !Str.contains(view(init(5)), "[Next]")
    and Str.contains(view(play(init(5), "u")), "Buttons: [Reveal] [Humans] [Level] [Reset] [Help]")
    and !Str.contains(view(play(init(5), "u")), "[Auto]")
    and update(play(init(5), "u"), 1, "Auto").spent == []
    and Str.contains(update(play(init(5), "u"), 1, "Auto").notice, "Hand hidden")
    and Str.contains(view({ ..init(5), done: Bool.True }), "Buttons: [Next] [Reset] [Help]")

# Lane XI: invalid/context-wrong input explains itself, state untouched.
expect Str.contains(update(init(5), 1, "next").notice, "Next unlocks")
    and update(init(5), 1, "next").path == ""
    and Str.contains(update(play(init(5), "dx"), 1, "bogus").notice, "CPU seat")
    and Str.contains(update(play(init(5), "uuuxx"), 1, "humans").notice, "Setup locked")
    and Str.contains(update(init(5), 1, "bid 99").notice, "Bid a rank from 1 to 13")

# Lane XI: rank names select, "bid N" seals, spent ranks are refused.
expect {
    picked = update(init(5), 1, "K")
    sealed = update(init(5), 1, "bid 13")
    round_done = update(play(play(init(5), "uuu"), "x"), 1, "bid13")
    back = play(round_done, "xxxxxx")
    refused = update(play(back, "x"), 1, "k")
    picked.cursor == 13 and Str.contains(picked.notice, "Selected rank 13")
        and sealed.spent == [13]
        and Str.contains(refused.notice, "already spent") and refused.cursor == 1
        and refused.spent == back.spent
}

# Lane XI: hint names its suggestion; transient notices are not stored
# in the snapshot, but every replayed field still round-trips.
expect Str.contains(update(init(5), 1, "Hint").notice, "Hint: rank")
    and restore(snapshot(update(init(5), 1, "bogus"))).path == ""
    and restore(snapshot(update(init(5), 1, "bogus"))).scores == [0, 0, 0, 0]
    and restore(snapshot(update(init(5), 1, "bogus"))).notice == "Highest bid takes the cargo."

# Lane XI: played to completion — P1 bids the top card every round
# against low bids, then P1 bids low against P2's top card. Identical
# hands cross at rank 7: the top bidder wins the first six cargoes,
# every later round ties at the top, and that carry is lost at sea.
# The snapshot stores no notice, so restore must reproduce every core
# field exactly and show the canonical final-round notice.
expect {
    won = List.fold(List.repeat("", 13), play(init(9), "uuu"), |m, _v| play(m, "xaxxxxxxx"))
    early = List.fold(List.sublist(won.prizes, { start: 0, len: 6 }), 0, |a, n| a + n)
    late = List.fold(List.sublist(won.prizes, { start: 6, len: 7 }), 0, |a, n| a + n)
    won.done and won.scores == [early, 0, 0, 0] and won.carry == late
        and early + late == 91 and outcome(won) == "p1"
        and Str.contains(view(won), "P1 WINS")
        and won.notice == "P1-P4  1 K K K   Lost at sea ${won.carry.to_str()}"
        and restore(snapshot(won)) == { ..won, notice: "P1-P4  1 K K K   Lost at sea ${won.carry.to_str()}" }
}
expect {
    lost = List.fold(List.repeat("", 13), play(init(9), "uuu"), |m, _v| play(m, "xxxaxxxxx"))
    early = List.fold(List.sublist(lost.prizes, { start: 0, len: 6 }), 0, |a, n| a + n)
    late = List.fold(List.sublist(lost.prizes, { start: 6, len: 7 }), 0, |a, n| a + n)
    lost.done and lost.scores == [0, early, 0, 0] and lost.carry == late
        and early + late == 91 and outcome(lost) == "p2"
        and Str.contains(view(lost), "P2 WINS")
        and lost.notice == "P1-P4  K 1 K K   Lost at sea ${lost.carry.to_str()}"
        and restore(snapshot(lost)) == { ..lost, notice: "P1-P4  K 1 K K   Lost at sea ${lost.carry.to_str()}" }
}

# Lane XI: solo win/lose banners with grades, draw banner, clinch line.
expect Str.contains(view({ ..init(5), done: Bool.True, scores: [40, 20, 20, 11] }), "YOU WIN")
    and Str.contains(view({ ..init(5), done: Bool.True, scores: [40, 20, 20, 11] }), "grade S")
    and Str.contains(view({ ..init(5), done: Bool.True, scores: [10, 40, 20, 21] }), "GAME OVER")
    and Str.contains(view({ ..init(5), done: Bool.True, humans: 4, scores: [30, 30, 20, 11] }), "DRAW")
    and Str.contains(view({ ..init(5), scores: [50, 10, 0, 0] }), "CLINCHED")
    and Str.contains(view(init(5)), "Opening")

# Lane ZB: solo auctions played to completion with button labels only
# (Auto for P1, Advance for the CPU seats, exactly as advertised).
# Seed 1 is a rout for the policy bid; seed 0 buries it. The final
# notice is the canonical round result, so restore reproduces both.
expect {
    won = List.fold(List.repeat("", 26), init(1), |m, _v|
        update(m, 1, if cpu(m) { "Advance" } else { "Auto" }))
    won.done and won.scores == [44, 3, 25, 2] and won.carry == 17
        and outcome(won) == "p1" and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(won), "grade S")
        and Str.contains(view(won), "Buttons: [Next] [Reset] [Help]")
        and restore(snapshot(won)) == won
}
expect {
    lost = List.fold(List.repeat("", 26), init(0), |m, _v|
        update(m, 1, if cpu(m) { "Advance" } else { "Auto" }))
    lost.done and lost.scores == [5, 15, 45, 17] and lost.carry == 9
        and outcome(lost) == "p3" and Str.contains(view(lost), "GAME OVER")
        and Str.contains(view(lost), "grade F")
        and restore(snapshot(lost)) == lost
}

# Lane ZB: refusals are labelled ERROR and change no game state;
# the grade scale runs S-F and multiplayer finishes are graded too.
expect {
    refused = update(init(5), 1, "bogus")
    Str.starts_with(refused.notice, "ERROR: Unknown command")
        and refused.path == "" and refused.spent == [] and refused.scores == [0, 0, 0, 0]
        and refused.cursor == init(5).cursor and refused.humans == 1
        and grade(38) == "S" and grade(14) == "D" and grade(13) == "F" and grade(0) == "F"
        and Str.contains(view({ ..init(5), done: Bool.True, humans: 4, scores: [40, 20, 20, 11] }), "P1 WINS — 40 cargo, grade S")
        and Str.contains(view({ ..init(5), done: Bool.True, humans: 4, scores: [30, 30, 20, 11] }), "grade B")
}

# Lane ZB: Next escalates one level (capped at Hard) keeping seats,
# while Reset still replays the same deal at the same setup.
expect {
    easy_done = { ..init(5), done: Bool.True, humans: 2, difficulty: 1 }
    hard_done = { ..init(5), done: Bool.True, humans: 2, difficulty: 3 }
    stepped = update(easy_done, 1, "Next")
    capped = update(hard_done, 1, "Next")
    stepped.seed == 6 and stepped.humans == 2 and stepped.difficulty == 2
        and capped.seed == 6 and capped.humans == 2 and capped.difficulty == 3
        and Str.contains(view(easy_done), "level up")
}

# Oracle (R4.16): records() emits dynamic Cohort fields matching selected difficulty.
expect {
    m_easy = { ..init(1), difficulty: 1 }
    m_norm = { ..init(1), difficulty: 2 }
    m_hard = { ..init(1), difficulty: 3 }
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}
