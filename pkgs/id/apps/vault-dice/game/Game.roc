# Six contracts for each player, five dice and three rolls per turn.
import lib.RocText
import lib.Pointer
import lib.RocJson
import rng.Rng
import kit.Tape

Model : {
    seed : U64, rng : U64, humans : U64, difficulty : U64, seat : U64,
    scores : List(U64), path : Str, notice : Str, done : Bool,
    dice : List(U64), rolls : U64, mask : U64, cursor : U64,
    target : U64, used : List(U64), turn : U64,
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

## On-screen buttons (last view line) so nav/hold/roll/bank need no keyboard.
button_key : Model, U64 -> Str
button_key = |m, x|
    if x < 4 { "a" }
    else if x < 8 { "d" }
    else if x < 17 { "z" }
    else if x < 26 { "x" }
    else if x < 35 { "f" }
    else if x < 48 { "s" }
    else if x < 56 { if m.done { "reset" } else if cpu(m) { "c" } else { "b" } }
    else { "" }

pointer : Model, Str -> Model
pointer = |m, key| match RocJson.decode(key) {
    Ok(doc) => {
        tap = Pointer.read(doc)
        if tap.release and tap.is_click and tap.button == "primary" and (tap.y == 9 or tap.y == 10) {
            update(m, 1, button_key(m, tap.x))
        } else { m }
    }
    Err(_) => m
}

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if Str.contains(key, "{") { pointer(m, key) }
    else if key == "reset" { init(m.seed) }
    else if m.done { m }
    else if m.path == "" and key == "u" { { ..m, humans: m.humans % 4 + 1 } }
    else if m.path == "" and key == "v" { { ..m, difficulty: m.difficulty % 3 + 1 } }
    else if cpu(m) { if key == "c" { auto_move(m) } else { m } }
    else if key == "b" { auto_move(m) }
    else if key == "x" and m.rolls < 3 and m.mask != 31 { roll(m, m.mask) }
    else if m.rolls == 0 { m }
    else if key == "f" { bank(m, m.target) }
    else if key == "w" { choose(m, 5) }
    else if key == "s" { choose(m, 1) }
    else if key == "a" { { ..m, cursor: (m.cursor + 4) % 5 } }
    else if key == "d" { { ..m, cursor: (m.cursor + 1) % 5 } }
    else if key == "z" and m.rolls < 3 { { ..m, mask: toggle(m.mask, m.cursor) } }
    else { m }

view : Model -> Str
view = |m| {
    round = if m.done { 6 } else { m.turn / 4 + 1 }
    title = "VAULT DICE  ${round.to_str()}/6"
    dice = if m.rolls == 0 { "- - - - -" } else { Str.join_with(List.map(m.dice, |die| die.to_str()), " ") }
    locks = Str.join_with(List.map(slots, |i| if marked(m.mask, i) { "H" } else { "." }), " ")
    line = "Die  ${(m.cursor + 1).to_str()}   Rolls  ${m.rolls.to_str()}"
    preview =
        if m.done { "All contracts complete" }
        else if m.rolls == 0 { "X roll  /  3 tries per turn" }
        else {
            preview_gain = (List.get(card(m.dice), m.target) ?? 0)
            preview_bonus = if preview_gain >= 30 { " +5 vault bonus" } else { "" }
            "W/S  ${name(m.target)} +${preview_gain.to_str()}${preview_bonus}   F bank"
        }
    hint =
        if m.done { "Final scores" }
        else if m.rolls == 3 or m.mask == 31 { "Bank or choose a contract" }
        else { "A/D die  Z hold  X roll" }
    "${title}\n${standings(m)}\nDice  ${dice}\nLocks  ${locks}\n${line}\n${preview}\n${m.notice}\n${hint}\n${settings(m)}\n[<] [>] [Hold Z] [Roll X] [Bank F] [Contract S] [Auto B]"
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
    summary = "Vault Dice ${phase}, ${standings(m)}"
    result = "{\"app_id\":\"vault-dice\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score},\"outcome\":\"${phase}\",\"summary\":\"${summary}\"}"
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
    "V4${seed.to_str()}${m.humans.to_str()}${m.difficulty.to_str()}${(10 + m.mask).to_str()}${(10 + m.target * 5 + m.cursor).to_str()}${m.path}"
}

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    if n < 19 or n > 211 or n % 2 == 0 { init(0) }
    else {
        seed = number(bytes, 2, 11)
        humans = number(bytes, 13, 1)
        difficulty = number(bytes, 14, 1)
        if seed < 10000000000 or humans < 1 or humans > 4 or difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            start = init(seed - 10000000000)
            ready = { ..start, humans: humans, difficulty: difficulty }
            base = ready
            steps = List.map_with_index(List.repeat("", (n - 19) / 2), |_v, i| i)
            replay = List.fold(steps, base, |m, i| {
                code = number(bytes, 19 + i * 2, 2)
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
expect play(init(3), "uuuuvvv?c") == init(3)
expect play(init(3), "uuvv").humans == 3 and play(init(3), "uuvv").difficulty == 1
expect restore(snapshot(play(init(3), "uuvv"))) == play(init(3), "uuvv")
expect restore("bad") == init(0) and restore("XK1000000000012") == init(0)
expect update(init(10), 1, "tick") == init(10)
expect layout(init(4), 320, 480) == view(init(4)) and Str.contains(wants(init(4)), "subscribe")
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
    full.mask == 31 and play(full, "x") == full and play(last, "xz") == last and
        restore(snapshot(full)) == full and restore_move(last, 10) == last
}
expect {
    turn = play(init(1), "xwf")
    turn.used == [32, 0, 0, 0] and cpu(turn) and play(turn, "fubxvs") == turn and
        restore(snapshot(turn)) == turn and Str.contains(records(turn), "\"cpu\":true")
}
expect play(init(3), "wsfadz") == init(3) and play(init(3), "xw").target == 5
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
finish = List.fold(List.repeat("", 96), play(init(2147483645), "v"), |m, _v| update(m, 1, if cpu(m) { "c" } else { "b" }))
expect finish.done and !cpu(finish) and finish.used == [63, 63, 63, 63] and finish.turn == 24
expect play(finish, "wxsdcvbf") == finish and update(finish, 1, "reset") == init(2147483645)
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}11") == init(0)
expect Str.contains(records(finish), "vault-dice") and Str.contains(view(finish), "Final scores")

# Lane QY oracles: vault bonus, button row drives roll/bank.
expect {
    crown = { ..play(init(1), "x"), dice: [4, 4, 4, 4, 4], target: 5 }
    banked = bank(crown, 5)
    (List.get(banked.scores, 0) ?? 0) == 55 and Str.contains(banked.notice, "vault bonus")
}
expect update(init(7), 1, Pointer.click("primary", 20, 9)) == play(init(7), "x")
expect Str.contains(view(init(7)), "[Roll X]") and Str.contains(view(init(7)), "[Bank F]")
