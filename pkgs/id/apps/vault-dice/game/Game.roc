# Six contracts for each player, five dice and three rolls per turn.
import lib.RocText
import lib.Pointer
import lib.RocJson
import rng.Rng
import kit.Tape
import primitives.Cohort

Model : {
    seed : U64, rng : U64, humans : U64, difficulty : U64, seat : U64,
    scores : List(U64), path : Str, notice : Str, done : Bool,
    dice : List(U64), rolls : U64, mask : U64, cursor : U64,
    target : U64, used : List(U64), turn : U64,
    level : U64, games : U64, forfeits : U64, autos : U64,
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

number : List(U8), U64, U64 -> U64
number = |bytes, start, len| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: start, len: len }))) {
    Ok(n) => n
    Err(_) => 0
}

contracts : List(U64)
contracts = [0, 1, 2, 3, 4, 5]

faces : List(U64)
faces = [1, 2, 3, 4, 5, 6]

slots : List(U64)
slots = [0, 1, 2, 3, 4]

init : U64 -> Model
init = |seed| {
    seed: seed % 2147483646, rng: seed % 2147483646 + 1, humans: 1, difficulty: 2, seat: 1,
    scores: [0, 0, 0, 0], path: "", notice: "Choose each contract once.", done: Bool.False,
    dice: [], rolls: 0, mask: 0, cursor: 0, target: 0, used: [0, 0, 0, 0], turn: 0,
    level: 1, games: 0, forfeits: 0, autos: 0,
}

# Campaign layer: par rises with level, so a win at/above par escalates
# and a loss or draw eases. Auto decisions and forfeits are grade debt,
# never free: b costs 5 grade points each, a mid-game reset forfeits
# for 15, so neither the oracle nor seed-shopping can farm a grade.
par : Model -> U64
par = |m| 80 + m.level * 10

human_best : Model -> U64
human_best = |m| List.fold(seats, 0, |best, p|
    if p <= m.humans and (List.get(m.scores, p - 1) ?? 0) > best { (List.get(m.scores, p - 1) ?? 0) } else { best })

cpu_best : Model -> U64
cpu_best = |m| List.fold(seats, 0, |best, p|
    if p > m.humans and (List.get(m.scores, p - 1) ?? 0) > best { (List.get(m.scores, p - 1) ?? 0) } else { best })

grade_points : Model -> U64
grade_points = |m| {
    due = m.autos * 5 + m.forfeits * 15
    if human_best(m) > due { human_best(m) - due } else { 0 }
}

grade : Model -> Str
grade = |m| {
    points = grade_points(m)
    target = par(m)
    if points >= target + 45 { "S" }
    else if points >= target + 30 { "A" }
    else if points >= target + 15 { "B" }
    else if points >= target { "C" }
    else if points + 15 >= target { "D" }
    else if points + 30 >= target { "E" }
    else { "F" }
}

bit : U64 -> U64
bit = |i| (List.get([1, 2, 4, 8, 16, 32], i) ?? 0)

marked : U64, U64 -> Bool
marked = |mask, i| (mask / bit(i)) % 2 == 1

toggle : U64, U64 -> U64
toggle = |mask, i| if marked(mask, i) { mask - bit(i) } else { mask + bit(i) }

name : U64 -> Str
name = |i| match List.get(["Sum", "Pairs", "Triple", "Run", "House", "Crown"], i) {
    Ok(label) => label
    Err(_) => ""
}

available : Model -> List(U64)
available = |m| List.keep_if(contracts, |c| !marked((List.get(m.used, m.seat - 1) ?? 0), c))

# A scorecard gives the six simultaneous legal previews without exposing
# any future dice from the generator.
count : List(U64), U64 -> U64
count = |dice, value| List.len(List.keep_if(dice, |die| die == value))

card : List(U64) -> List(U64)
card = |dice| {
    sum = List.fold(dice, 0, |n, die| n + die)
    freq = List.map(faces, |face| count(dice, face))
    same = high(freq)
    pairs = List.fold(faces, 0, |n, face| if (List.get(freq, face - 1) ?? 0) >= 2 { n + 2 * face } else { n })
    triple = if same >= 3 { sum + 8 } else { 0 }
    streak = List.fold(freq, { best: 0, len: 0 }, |prev, n| {
        len = if n > 0 { prev.len + 1 } else { 0 }
        { best: if len > prev.best { len } else { prev.best }, len: len }
    })
    run = if streak.best == 5 { 35 } else if streak.best == 4 { 25 } else { 0 }
    house = if same == 3 and List.any(freq, |n| n == 2) { 30 } else { 0 }
    crown = if same == 5 { 50 } else if same == 4 { 40 } else { 0 }
    [sum, pairs, triple, run, house, crown]
}

choose : Model, U64 -> Model
choose = |m, direction| {
    order = List.map(faces, |i| (m.target + i * direction) % 6)
    valid = List.keep_if(order, |i| !marked((List.get(m.used, m.seat - 1) ?? 0), i))
    { ..m, target: (List.get(valid, 0) ?? 0) }
}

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
        cursor: 0, target: (List.get(available(m), 0) ?? 0), path: "${m.path}${code.to_str()}",
    }
}

bank : Model, U64 -> Model
bank = |m, target| {
    base_gain = (List.get(card(m.dice), target) ?? 0)
    bonus = if base_gain >= 30 { 5 } else { 0 }
    gain = base_gain + bonus
    seat = m.seat - 1
    scores = put(m.scores, seat, (List.get(m.scores, seat) ?? 0) + gain)
    used = put(m.used, seat, (List.get(m.used, seat) ?? 0) + bit(target))
    done = m.turn == 23
    code = 42 + target
        notice = if bonus > 0 { "P${m.seat.to_str()}  ${name(target)} +${gain.to_str()} (vault bonus +5)" } else { "P${m.seat.to_str()}  ${name(target)} +${gain.to_str()}" }
    next = {
        ..m, done: done, scores: scores, used: used, notice: notice, turn: m.turn + 1,
        seat: if done { m.seat } else { m.seat % 4 + 1 }, path: "${m.path}${code.to_str()}",
        dice: [], mask: 0, cursor: 0, rolls: 0,
    }
    { ..next, target: (List.get(available(next), 0) ?? 0) }
}

# A human can take over from a suggested roll and change any choice.
# Only bank and roll decisions survive in the committed tape.
restore_move : Model, U64 -> Model
restore_move = |m, code|
    if code >= 10 and code <= 40 and m.rolls < 3 and (m.rolls != 0 or code == 10) { roll(m, code - 10) }
    else if code >= 42 and code <= 47 and m.rolls > 0 and !marked((List.get(m.used, m.seat - 1) ?? 0), code - 42) { bank(m, code - 42) }
    else { m }

position : Model, U64, U64 -> Model
position = |m, locks, select|
    if m.done or cpu(m) or m.rolls == 0 or locks < 10 or locks > 41 or select < 10 or select > 39 { m }
    else {
        target = (select - 10) / 5
        if marked((List.get(m.used, m.seat - 1) ?? 0), target) { m }
        else { { ..m, mask: locks - 10, target: target, cursor: select % 5 } }
    }

# Normal keeps the largest group. Hard can hold a straight in progress
# or save two pairs for a house even when neither is the largest payout.
plan : Model -> U64
plan = |m| {
    best = List.fold(faces, 1, |prev, f| if count(m.dice, f) >= count(m.dice, prev) { f } else { prev })
    distinct = List.len(List.keep_if(faces, |f| count(m.dice, f) > 0))
    unlocked = (List.get(m.used, m.seat - 1) ?? 0)
    keep_run = m.difficulty == 3 and !marked(unlocked, 3) and distinct >= 4
    keep_pairs = m.difficulty == 3 and !marked(unlocked, 4) and distinct == 3
    List.fold(slots, 0, |mask, i| {
        die = (List.get(m.dice, i) ?? 0)
        keep =
            if keep_run { !List.any(slots, |k| k < i and (List.get(m.dice, k) ?? 0) == die) }
            else if keep_pairs { count(m.dice, die) >= 2 }
            else { die == best }
        if keep { mask + bit(i) } else { mask }
    })
}

auto_move : Model -> Model
auto_move = |m|
    if m.rolls == 0 { roll(m, 0) }
    else {
        options = available(m)
        values = card(m.dice)
        top = List.fold(options, (List.get(options, 0) ?? 0), |prev, c| if (List.get(values, c) ?? 0) >= (List.get(values, prev) ?? 0) { c } else { prev })
        if m.difficulty == 1 { bank(m, (List.get(options, 0) ?? 0)) }
        else if m.rolls == 3 or (List.get(values, top) ?? 0) >= 30 { bank(m, top) }
        else {
            mask = plan(m)
            if mask == 31 { bank(m, top) } else { roll(m, mask) }
        }
    }

## Verbatim state-aware buttons (last view line): exactly the commands
## the deck can send right now, and allowed() is the same gate update
## enforces, so the row can never offer a dead or invalid action.
allowed : Model, Str -> Bool
allowed = |m, key|
    if key == "reset" { Bool.True }
    else if m.done { key == "next" }
    else if m.path == "" and (key == "u" or key == "v") { Bool.True }
    else if cpu(m) { key == "c" }
    else if key == "b" { Bool.True }
    else if key == "x" { m.rolls < 3 and m.mask != 31 }
    else if m.rolls == 0 { Bool.False }
    else if key == "f" or key == "w" or key == "s" or key == "a" or key == "d" { Bool.True }
    else if key == "z" { m.rolls < 3 }
    else { Bool.False }

buttons : Model -> List(Str)
buttons = |m|
    if m.done { ["next", "reset"] }
    else if cpu(m) { ["c", "reset"] }
    else if m.path == "" { ["u", "v", "x", "b", "reset"] }
    else if m.rolls == 0 { ["x", "b", "reset"] }
    else if m.rolls == 3 { ["a", "d", "w", "s", "f", "b", "reset"] }
    else if m.mask == 31 { ["a", "d", "z", "w", "s", "f", "b", "reset"] }
    else { ["a", "d", "z", "x", "w", "s", "f", "b", "reset"] }

button_key : Model, U64 -> Str
button_key = |m, x| {
    found = List.fold(buttons(m), { pos: 9, key: "" }, |acc, key| {
        width = List.len(Str.to_utf8(key))
        if acc.key != "" { acc }
        else if x >= acc.pos and x < acc.pos + width { { pos: acc.pos + width + 1, key: key } }
        else { { pos: acc.pos + width + 1, key: "" } }
    })
    found.key
}

pointer : Model, Str -> Model
pointer = |m, key| match RocJson.decode(key) {
    Ok(doc) => {
        tap = Pointer.read(doc)
        if tap.release and tap.is_click and tap.button == "primary" and (tap.y == 10 or tap.y == 11) {
            update(m, 1, button_key(m, tap.x))
        } else { m }
    }
    Err(_) => m
}

# Next seed comes from the live generator state, not seed+1, so a
# memorised opening cannot be replayed; setup (humans/difficulty)
# always survives. Before any roll reset only re-keeps the setup on
# the same seed; mid-game it is a forfeit loss with grade debt;
# after the final bank it is the next game, escalating on a win at
# or above par and easing on a loss or draw.
next_seed : Model -> U64
next_seed = |m| (m.rng + 1000003 + m.games * 7919) % 2147483646

restart : Model -> Model
restart = |m|
    if m.done {
        won = human_best(m) > cpu_best(m)
        level =
            if won and human_best(m) >= par(m) and m.level < 9 { m.level + 1 }
            else if won { m.level }
            else if m.level > 1 { m.level - 1 }
            else { 1 }
        fresh = init(next_seed(m))
        notice =
            if level > m.level { "NOTICE: win at par - Level ${level.to_str()}, par ${(80 + level * 10).to_str()}. Setup kept, new seed." }
            else if won { "NOTICE: win below par - Level ${level.to_str()} again, par ${(80 + level * 10).to_str()}. Setup kept, new seed." }
            else { "NOTICE: loss or draw - level eases to ${level.to_str()}, par ${(80 + level * 10).to_str()}. Setup kept, new seed." }
        {
            ..fresh, humans: m.humans, difficulty: m.difficulty, level: level,
            games: if m.games < 99 { m.games + 1 } else { 99 }, notice: notice,
        }
    } else if m.path == "" {
        {
            ..init(m.seed), humans: m.humans, difficulty: m.difficulty,
            level: m.level, games: m.games, forfeits: m.forfeits,
            notice: "NOTICE: setup kept on the same seed - no rolls seen yet.",
        }
    } else {
        level = if m.level > 1 { m.level - 1 } else { 1 }
        fresh = init(next_seed(m))
        {
            ..fresh, humans: m.humans, difficulty: m.difficulty, level: level,
            games: if m.games < 99 { m.games + 1 } else { 99 },
            forfeits: if m.forfeits < 99 { m.forfeits + 1 } else { 99 },
            notice: "NOTICE: forfeit counts as a loss (-15 grade, level eases). Setup kept, new seed.",
        }
    }

clear_error : Model -> Model
clear_error = |m| if Str.starts_with(m.notice, "ERROR") { { ..m, notice: "Ready." } } else { m }

dispatch : Model, Str -> Model
dispatch = |m, key|
    if key == "reset" or key == "next" { restart(m) }
    else if key == "u" { { ..m, humans: m.humans % 4 + 1 } }
    else if key == "v" { { ..m, difficulty: m.difficulty % 3 + 1 } }
    else if key == "c" { auto_move(m) }
    else if key == "b" { { ..auto_move(m), autos: if m.autos < 99 { m.autos + 1 } else { 99 } } }
    else if key == "x" { roll(m, m.mask) }
    else if key == "f" { bank(m, m.target) }
    else if key == "w" { choose(m, 5) }
    else if key == "s" { choose(m, 1) }
    else if key == "a" { { ..m, cursor: (m.cursor + 4) % 5 } }
    else if key == "d" { { ..m, cursor: (m.cursor + 1) % 5 } }
    else if key == "z" { { ..m, mask: toggle(m.mask, m.cursor) } }
    else { m }

# Exact arity, exact spelling: junk, extra arguments, capitals and
# currently-invalid commands are a loud ERROR with zero state change
# beyond the notice. tick is the host heartbeat, not a player command.
update : Model, U64, Str -> Model
update = |m, _pid, key|
    if Str.contains(key, "{") { pointer(m, key) }
    else if key == "tick" { m }
    else if allowed(m, key) { dispatch(clear_error(m), key) }
    else { { ..m, notice: "ERROR: invalid command here - no state change. Valid commands are on the Buttons row." } }

view : Model -> Str
view = |m| {
    round = if m.done { 6 } else { m.turn / 4 + 1 }
    title = "VAULT DICE  ${round.to_str()}/6  Level ${m.level.to_str()}"
    goal = "GOAL: best human beats the CPUs and reaches par ${par(m).to_str()} to raise the level; grade S-F is scored against par."
    danger = "DANGER: each contract once - a zero bank wastes it; b auto costs 5 grade, mid-game reset forfeits for 15."
    dice = if m.rolls == 0 { "- - - - -" } else { Str.join_with(List.map(m.dice, |die| die.to_str()), " ") }
    locks = Str.join_with(List.map(slots, |i| if marked(m.mask, i) { "H" } else { "." }), " ")
    debt = m.autos * 5 + m.forfeits * 15
    line = "Die  ${(m.cursor + 1).to_str()}   Rolls  ${m.rolls.to_str()}/3   Par  ${par(m).to_str()}   Grade debt  ${debt.to_str()}"
    preview =
        if m.done { "Final: ${outcome(m)}  Grade ${grade(m)} (best human ${human_best(m).to_str()} vs par ${par(m).to_str()}, debt ${debt.to_str()})" }
        else if cpu(m) { "CPU to play - c advances it" }
        else if m.rolls == 0 { "x rolls  /  3 tries per turn, then bank one unspent contract" }
        else {
            preview_gain = (List.get(card(m.dice), m.target) ?? 0)
            preview_bonus = if preview_gain >= 30 { " +5 vault bonus" } else { "" }
            "w/s contract  ${name(m.target)} +${preview_gain.to_str()}${preview_bonus}   f banks it"
        }
    row = Str.join_with(buttons(m), " ")
    "${title}\n${goal}\n${danger}\n${standings(m)}\nDice  ${dice}\nLocks  ${locks}\n${line}\n${preview}\n${m.notice}\n${settings(m)}\nButtons: ${row}"
}

# Each of 24 turns commits up to three rolls and one bank. Preserve
# live selection and locks separately so navigation costs no log space.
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
    diff = if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }
    if m.done { "${outcome(m)}  /  next or reset: win at par raises the level, loss or draw eases it" }
    else if cpu(m) { "P${m.seat.to_str()} CPU (${diff})  /  c advance" }
    else if m.path == "" { "u humans ${m.humans.to_str()}  v ${diff}  x roll  b auto (-5 grade)" }
    else { "P${m.seat.to_str()} to play  /  a/d die  z hold  x roll  w/s contract  f bank  b auto (-5 grade)" }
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
    score = high(m.scores).to_str()
    automatic = if cpu(m) { "true" } else { "false" }
    grade_text = if m.done { grade(m) } else { "none" }
    summary = "Vault Dice ${phase}, ${standings(m)}"
    result = "{\"app_id\":\"vault-dice\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score},\"outcome\":\"${phase}\",\"summary\":\"${summary}\"}"
    points = "\"p1\":${(List.get(m.scores, 0) ?? 0).to_str()},\"p2\":${(List.get(m.scores, 1) ?? 0).to_str()},\"p3\":${(List.get(m.scores, 2) ?? 0).to_str()},\"p4\":${(List.get(m.scores, 3) ?? 0).to_str()}"
    "{${points},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${automatic},\"score\":${score},\"level\":${m.level.to_str()},\"par\":${par(m).to_str()},\"grade\":\"${grade_text}\",\"games\":${m.games.to_str()},\"forfeits\":${m.forfeits.to_str()},\"autos\":${m.autos.to_str()},\"app_result\":${result}}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |acc, b| update(acc, 1, b))

# Recompute scores and secret information from the initial seed. Reject
# noncanonical, invalid or trailing actions by exact round-trip equality.
# Legacy V4 snapshots restore unchanged and a default campaign state
# still encodes byte-identically as V4; V5 additively carries
# level/games/forfeits/autos, bounded to reachable values (autos cannot
# exceed committed moves, forfeits cannot exceed games, level cannot
# exceed games+1), so forged campaign fields are rejected.
pad2 : U64 -> Str
pad2 = |n| if n % 100 < 10 { "0${(n % 100).to_str()}" } else { (n % 100).to_str() }

snapshot : Model -> Str
snapshot = |m| {
    seed = m.seed + 10000000000
    body = "${seed.to_str()}${m.humans.to_str()}${m.difficulty.to_str()}${(10 + m.mask).to_str()}${(10 + m.target * 5 + m.cursor).to_str()}"
    if m.level == 1 and m.games == 0 and m.forfeits == 0 and m.autos == 0 {
        "V4${body}${m.path}"
    } else {
        "V5${body}${m.level.to_str()}${pad2(m.games)}${pad2(m.forfeits)}${pad2(m.autos)}${m.path}"
    }
}

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    is5 = (List.get(bytes, 1) ?? 0) == 53
    header = if is5 { 26 } else { 19 }
    if n < header or n > header + 192 or (n - header) % 2 == 1 { init(0) }
    else {
        seed = number(bytes, 2, 11)
        humans = number(bytes, 13, 1)
        difficulty = number(bytes, 14, 1)
        level = if is5 { number(bytes, 19, 1) } else { 1 }
        games = if is5 { number(bytes, 20, 2) } else { 0 }
        forfeits = if is5 { number(bytes, 22, 2) } else { 0 }
        autos = if is5 { number(bytes, 24, 2) } else { 0 }
        steps_count = (n - header) / 2
        if seed < 10000000000 or humans < 1 or humans > 4 or difficulty < 1 or difficulty > 3 or level < 1 or level > 9 or autos > steps_count or forfeits > games or level > games + 1 {
            init(0)
        } else {
            start = init(seed - 10000000000)
            ready = { ..start, humans: humans, difficulty: difficulty, level: level, games: games, forfeits: forfeits, autos: autos }
            steps = List.map_with_index(List.repeat("", steps_count), |_v, i| i)
            replay = List.fold(steps, ready, |m, i| {
                code = number(bytes, header + i * 2, 2)
                if m.done { m }
                else if cpu(m) { update(m, 1, "c") }
                else { restore_move(m, code) }
            })
            candidate = position(replay, number(bytes, 15, 2), number(bytes, 17, 2))
            if snapshot(candidate) == s { candidate } else { init(0) }
        }
    }
}

# Oracles: user setup cycles, ABI projections and denial of invalid moves.
expect {
    m = play(init(3), "uuuuvvv?c")
    m.humans == 1 and m.difficulty == 2 and m.path == "" and m.scores == [0, 0, 0, 0] and Str.starts_with(m.notice, "ERROR")
}
expect play(init(3), "uuvv").humans == 3 and play(init(3), "uuvv").difficulty == 1
expect restore(snapshot(play(init(3), "uuvv"))) == play(init(3), "uuvv")
expect restore("bad") == init(0) and restore("XK1000000000012") == init(0)
expect update(init(10), 1, "tick") == init(10)
expect layout(init(4), 320, 480) == view(init(4)) and Str.starts_with(wants(init(4)), "{")
expect Str.contains(records(init(3)), "\"cpu\":false") and Str.contains(records(init(3)), "\"humans\":1")
expect outcome({ ..init(4), done: Bool.True, scores: [2, 4, 4, 1] }) == "draw"
expect outcome({ ..init(4), done: Bool.True, scores: [2, 3, 4, 1] }) == "p3"

# Oracles: explicit payout vectors, independent locks and legal choices.
expect card([2, 3, 4, 5, 6]) == [20, 0, 0, 35, 0, 0]
expect card([1, 2, 3, 4, 4]) == [14, 8, 0, 25, 0, 0]
expect card([6, 6, 6, 2, 2]) == [22, 16, 30, 0, 30, 0]
expect card([2, 2, 2, 2, 1]) == [9, 4, 17, 0, 0, 40]
expect card([4, 4, 4, 4, 4]) == [20, 8, 28, 0, 0, 50]
expect List.all(contracts, |i| toggle(toggle(0, i), i) == 0 and marked(bit(i), i))
expect {
    turn = play(init(13), "xzdzsw")
    reroll = play(turn, "x")
    turn.mask == 3 and turn.target == 0 and turn.cursor == 1 and restore(snapshot(turn)) == turn and
        (List.get(turn.dice, 0) ?? 0) == (List.get(reroll.dice, 0) ?? 0) and (List.get(turn.dice, 1) ?? 0) == (List.get(reroll.dice, 1) ?? 0) and
        Str.contains(view(turn), "Locks  H H . . .") and play(turn, "zzad") == turn
}
expect {
    full = play(init(1), "xzdzdzdzdz")
    last = play(init(1), "xxx")
    full.mask == 31 and play(full, "x").path == full.path and play(full, "x").mask == 31 and
        Str.starts_with(play(full, "x").notice, "ERROR") and play(last, "xz").rolls == 3 and
        play(last, "xz").path == last.path and restore(snapshot(full)) == full and restore_move(last, 10) == last
}
expect {
    turn = play(init(1), "xwf")
    turn.used == [32, 0, 0, 0] and cpu(turn) and play(turn, "fubxvs").path == turn.path and
        play(turn, "fubxvs").scores == turn.scores and Str.starts_with(play(turn, "fubxvs").notice, "ERROR") and
        restore(snapshot(turn)) == turn and Str.contains(records(turn), "\"cpu\":true")
}
expect play(init(3), "wsfadz").path == "" and Str.starts_with(play(init(3), "wsfadz").notice, "ERROR") and play(init(3), "xw").target == 5
expect {
    m = { ..init(0), dice: [1, 2, 3, 4, 4], rolls: 1 }
    plan(m) == 24 and plan({ ..m, difficulty: 3 }) == 15 and auto_move({ ..m, difficulty: 1 }).scores == [14, 0, 0, 0]
}
expect {
    first = play(init(3), "uuuxfxfxfxfx")
    first.used == [1, 1, 1, 1] and first.target == 1 and play(first, "w").target == 5 and
        restore_move(first, 42) == first and restore(snapshot(play(first, "wza"))) == play(first, "wza")
}

# All seats complete exactly six distinct contracts.
finish = List.fold(List.repeat("", 96), play(init(2147483645), "v"), |m, _v| if m.done { m } else { update(m, 1, if cpu(m) { "c" } else { "b" }) })
expect finish.done and !cpu(finish) and finish.used == [63, 63, 63, 63] and finish.turn == 24
expect play(finish, "wxsdcvbf").scores == finish.scores and Str.starts_with(play(finish, "wxsdcvbf").notice, "ERROR")
expect {
    nxt = update(finish, 1, "reset")
    !nxt.done and nxt.games == 1 and nxt.difficulty == 3 and nxt.humans == 1 and nxt.path == "" and
        nxt.scores == [0, 0, 0, 0] and nxt.autos == 0 and nxt.forfeits == 0
}
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}11") == init(0)
expect Str.contains(records(finish), "vault-dice") and Str.contains(view(finish), "Grade ") and
    Str.contains(view(finish), "GOAL:") and Str.contains(view(finish), "DANGER:") and buttons(finish) == ["next", "reset"]

# Lane QY oracles: vault bonus, button row drives roll/bank.
expect {
    crown = { ..play(init(1), "x"), dice: [4, 4, 4, 4, 4], target: 5 }
    banked = bank(crown, 5)
    (List.get(banked.scores, 0) ?? 0) == 55 and Str.contains(banked.notice, "vault bonus")
}
expect update(init(7), 1, Pointer.click("primary", 13, 10)) == play(init(7), "x")
expect Str.contains(view(init(7)), "Buttons: u v x b reset") and !Str.contains(view(init(7)), "[Roll")

# Lane ZM oracles: state-aware buttons list only valid commands, in
# every phase, and every listed command is accepted by the gate.
expect buttons(init(7)) == ["u", "v", "x", "b", "reset"] and
    List.all(buttons(init(7)), |key| allowed(init(7), key)) and !allowed(init(7), "f") and !allowed(init(7), "next")
expect {
    cpu_turn = play(init(1), "xwf")
    rolled = play(init(1), "x")
    spent = play(init(1), "xxx")
    buttons(cpu_turn) == ["c", "reset"] and buttons(rolled) == ["a", "d", "z", "x", "w", "s", "f", "b", "reset"] and
        buttons(spent) == ["a", "d", "w", "s", "f", "b", "reset"] and !allowed(spent, "x") and !allowed(spent, "z") and
        List.all(buttons(spent), |key| allowed(spent, key))
}
expect Str.contains(view(play(init(1), "xwf")), "Buttons: c reset")

# Junk, extra arguments and capitals are loud ERRORs with zero state
# change beyond the notice; a valid command then clears the error.
expect {
    junk = update(init(3), 1, "x now")
    junk.path == "" and junk.scores == [0, 0, 0, 0] and junk.rolls == 0 and Str.starts_with(junk.notice, "ERROR") and
        Str.starts_with(update(init(3), 1, "xx").notice, "ERROR") and Str.starts_with(update(init(3), 1, "RESET").notice, "ERROR") and
        Str.starts_with(update(init(3), 1, "reset now").notice, "ERROR") and Str.starts_with(update(init(3), 1, "").notice, "ERROR") and
        !Str.starts_with(update(junk, 1, "x").notice, "ERROR") and update(junk, 1, "x").rolls == 1
}

# The auto oracle is not free: each b is 5 grade points of debt, and
# debt visibly drops the grade it would otherwise have earned.
expect play(init(3), "b").autos == 1 and play(init(3), "b").rolls == 1
expect grade({ ..init(3), done: Bool.True, scores: [95, 0, 0, 0] }) == "C" and
    grade({ ..init(3), done: Bool.True, scores: [95, 0, 0, 0], autos: 2 }) == "D" and
    grade({ ..init(3), done: Bool.True, scores: [95, 0, 0, 0], forfeits: 1 }) == "D"

# Every grade S-F is reachable against Level 1 par 90.
expect grade({ ..init(3), done: Bool.True, scores: [140, 0, 0, 0] }) == "S" and
    grade({ ..init(3), done: Bool.True, scores: [125, 0, 0, 0] }) == "A" and
    grade({ ..init(3), done: Bool.True, scores: [110, 0, 0, 0] }) == "B" and
    grade({ ..init(3), done: Bool.True, scores: [95, 0, 0, 0] }) == "C" and
    grade({ ..init(3), done: Bool.True, scores: [80, 0, 0, 0] }) == "D" and
    grade({ ..init(3), done: Bool.True, scores: [65, 0, 0, 0] }) == "E" and
    grade({ ..init(3), done: Bool.True, scores: [10, 0, 0, 0] }) == "F"

# Restart preserves setup; before any roll it keeps the same seed,
# mid-game it forfeits (debt accumulates, so seed-shopping cannot
# farm), and the forfeit state round-trips through a V5 snapshot.
expect {
    setup = play(init(3), "uv")
    kept = update(setup, 1, "reset")
    kept.humans == 2 and kept.difficulty == 3 and kept.seed == 3 and kept.path == "" and kept.forfeits == 0
}
expect {
    quit = update(play(init(3), "x"), 1, "reset")
    quit_again = update(play(quit, "x"), 1, "reset")
    quit.forfeits == 1 and quit.games == 1 and quit.path == "" and quit.scores == [0, 0, 0, 0] and
        Str.contains(quit.notice, "forfeit") and quit_again.forfeits == 2 and quit_again.games == 2 and
        restore(snapshot(quit)).forfeits == 1 and restore(snapshot(quit)).seed == quit.seed
}

# Win played to completion by button only: final bank wins at par,
# grades A, and next escalates to Level 2 keeping the setup.
expect {
    endgame = { ..init(5), humans: 4, seat: 4, turn: 23, rolls: 1, dice: [6, 6, 6, 6, 6], target: 5, scores: [120, 10, 10, 10], used: [63, 63, 63, 31] }
    won = update(endgame, 1, "f")
    nxt = update(won, 1, "next")
    won.done and outcome(won) == "p1" and grade(won) == "A" and buttons(won) == ["next", "reset"] and
        nxt.level == 2 and par(nxt) == 100 and nxt.games == 1 and nxt.humans == 4 and !nxt.done and
        Str.contains(nxt.notice, "Level 2") and restore(snapshot(nxt)).level == 2
}

# Loss played to completion by button only: CPU banks the last
# contract, grade F, and reset eases Level 3 back to Level 2.
expect {
    endgame = { ..init(5), level: 3, games: 2, seat: 4, turn: 23, rolls: 1, dice: [6, 6, 6, 6, 6], scores: [50, 10, 10, 60], used: [63, 63, 63, 31] }
    lost = update(endgame, 1, "c")
    nxt = update(lost, 1, "reset")
    buttons(endgame) == ["c", "reset"] and lost.done and outcome(lost) == "p4" and grade(lost) == "F" and
        nxt.level == 2 and nxt.games == 3 and nxt.humans == 1 and Str.contains(nxt.notice, "eases")
}

# Legacy V4 snapshots restore and default states encode byte-identically;
# forged V5 campaign fields beyond reachable bounds are rejected.
expect snapshot(init(3)) == "V410000000003121010" and restore("V410000000003121010") == init(3)
expect snapshot(play(init(13), "xzdzsw")) == "V41000000001312131110" and
    restore("V41000000001312131110") == play(init(13), "xzdzsw")
expect restore("V510000000003121010100009910") == init(0) and restore("V5100000000031210109000000") == init(0)
expect {
    auto_state = play(init(3), "b")
    Str.starts_with(snapshot(auto_state), "V5") and restore(snapshot(auto_state)).autos == 1 and
        restore(snapshot(auto_state)).path == auto_state.path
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
