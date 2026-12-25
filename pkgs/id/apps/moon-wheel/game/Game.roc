# Single-zero wheel. Choices 0..5 cover halves, 6 covers dozens,
# 7 is a straight, 8 a vertical split and 9 a three-number street.
# Z stakes 1-3 chips (capped by the stack): press a hot hand or
# protect a lead across the six spins instead of forced 1-chip bets.
import lib.RocText
import rng.Rng
import kit.Tape

Model : {
    seed : U64, rng : U64, chips : U64, rounds : U64,
    choice : U64, pick : U64, stake : U64, pocket : U64, trail : Str,
    status : Str, logbook : Str,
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

text_at : List(Str), U64 -> Str
text_at = |items, i| match List.get(items, i) {
    Ok(s) => s
    Err(_) => ""
}

init : U64 -> Model
init = |seed| {
    seed: seed % 2147483646, rng: seed % 2147483646 + 1, chips: 6, rounds: 0,
    choice: 0, pick: 0, stake: 1, pocket: 37, trail: "",
    status: "Six spins. Stake 1-3 chips with Z.", logbook: "",
}

red : U64 -> Bool
red = |n| List.any([1, 3, 5, 7, 9, 12, 14, 16, 18, 19, 21, 23, 25, 27, 30, 32, 34, 36], |p| p == n)

colour : U64 -> Str
colour = |n| if n == 0 { "Green" } else if red(n) { "Red" } else { "Black" }

options : U64 -> U64
options = |c| if c == 6 { 3 } else if c == 7 { 37 } else if c == 8 { 33 } else if c == 9 { 12 } else { 1 }

profit : U64 -> U64
profit = |c| if c == 6 { 2 } else if c == 7 { 35 } else if c == 8 { 17 } else if c == 9 { 11 } else { 1 }

covers : U64, U64, U64 -> Bool
covers = |c, p, n|
    if c == 7 { n == p }
    else if n == 0 { Bool.False }
    else if c == 0 { red(n) }
    else if c == 1 { !red(n) }
    else if c == 2 { n % 2 == 1 }
    else if c == 3 { n % 2 == 0 }
    else if c == 4 { n <= 18 }
    else if c == 5 { n >= 19 }
    else if c == 6 { (n - 1) / 12 == p }
    else if c == 8 { n == p + 1 or n == p + 4 }
    else { (n - 1) / 3 == p }

bet : U64, U64 -> Str
bet = |c, p| {
    width = if c == 6 { 12 } else if c == 9 { 3 } else { 1 }
    lo = p * width + 1
    hi = if c == 8 { lo + 3 } else { lo + width - 1 }
    if c == 6 { "Dozen ${lo.to_str()}-${hi.to_str()}" }
    else if c == 7 { "Straight ${p.to_str()}" }
    else if c == 8 { "Split ${lo.to_str()}/${hi.to_str()}" }
    else if c == 9 { "Street ${lo.to_str()}-${hi.to_str()}" }
    else { text_at(["Red", "Black", "Odd", "Even", "Low 1-18", "High 19-36"], c) }
}

wager : Model -> U64
wager = |m| if m.stake < m.chips { m.stake } else { m.chips }

spin : Model -> Model
spin = |m| {
    draw = Rng.park_miller_sample(m.rng, 37)
    n = draw.index
    hit = covers(m.choice, m.pick, n)
    stake = wager(m)
    gain = profit(m.choice) * stake
    change = if hit { "+${gain.to_str()}" } else { "-${stake.to_str()}" }
    {
        ..m,
        rng: draw.rng, pocket: n, rounds: m.rounds + 1,
        chips: if hit { m.chips + gain } else { m.chips - stake },
        status: "Last bet ${bet(m.choice, m.pick)} for ${stake.to_str()}  ${change}",
        trail: "${m.trail} ${n.to_str()}",
        logbook: "${m.logbook}${digit(m.choice + 10 * (stake - 1))}${digit(m.pick)}",
    }
}

select_full : Model, U64, U64, U64 -> Model
select_full = |m, choice, pick, stake|
    if choice > 9 or pick >= options(choice) or stake < 1 or stake > 3 or outcome(m) != "in_progress" { m }
    else { { ..m, choice: choice, pick: pick, stake: stake } }

select_at : Model, U64, U64 -> Model
select_at = |m, choice, pick| select_full(m, choice, pick, m.stake)

update : Model, U64, Str -> Model
update = |m, _pid, ev| {
    span = options(m.choice)
    if ev == "reset" { init(m.seed) }
    else if outcome(m) != "in_progress" { m }
    else if ev == "a" { select_at(m, (m.choice + 9) % 10, 0) }
    else if ev == "d" { select_at(m, (m.choice + 1) % 10, 0) }
    else if ev == "w" { select_at(m, m.choice, (m.pick + 1) % span) }
    else if ev == "s" { select_at(m, m.choice, (m.pick + span - 1) % span) }
    else if ev == "z" { { ..m, stake: m.stake % 3 + 1 } }
    else if ev == "x" { spin(m) }
    else { m }
}

view : Model -> Str
view = |m| {
    head = "MOON WHEEL  ${m.rounds.to_str()}/6  Play chips ${m.chips.to_str()}"
    latest = if m.pocket == 37 { "Ready" } else { "${m.pocket.to_str()} ${colour(m.pocket)}" }
    table = "Pocket ${latest}\n${bet(m.choice, m.pick)}  Stake ${wager(m).to_str()} chip(s)\nPays ${profit(m.choice).to_str()} to 1\nTrack${m.trail}"
    result = outcome(m)
    hint = if result != "in_progress" { "${result}  reset to replay" }
        else if m.rounds == 5 { "Final spin - press your luck or protect the lead." }
        else if m.choice < 6 { "Even bets lose on green zero." }
        else { "W/S changes the numbers." }
    "${head}\n${table}\n${m.status}\n${hint}\nA/D bet  W/S pick  Z stake  X spin\nGoal >6 chips"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

outcome : Model -> Str
outcome = |m|
    if m.rounds < 6 and m.chips >= 1 { "in_progress" }
    else if m.chips > 6 { "won" }
    else if m.chips == 6 { "draw" }
    else { "lost" }

records : Model -> Str
records = |m| {
    result = outcome(m)
    chips = m.chips.to_str()
    rounds = m.rounds.to_str()
    "{\"chips\":${chips},\"rounds\":${rounds},\"pocket\":${m.pocket.to_str()},\"app_result\":{\"app_id\":\"moon-wheel\",\"result_kind\":\"completion\",\"players\":[\"guest\"],\"outcome\":\"${result}\",\"score\":${chips},\"summary\":\"${chips} fictional chips, ${result}\"}}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |acc, b| update(acc, 1, b))

seed_value : List(U8) -> U64
seed_value = |bytes| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 2, len: 11 }))) {
    Ok(n) => if n >= 10000000000 { n - 10000000000 } else { 0 }
    Err(_) => 0
}

# Save the current selectors plus two digits per committed action;
# the choice digit also carries the stake (choice + 10 * (stake - 1)).
# Free cursor motion never extends this log. Rebuild chips by replay.
digit : U64 -> Str
digit = |n| match List.get(Str.to_utf8("0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ_"), n) {
    Ok(b) => RocText.text_of([b])
    Err(_) => "?"
}

number : List(U8), U64 -> U64
number = |bytes, i| match List.get(bytes, i) {
    Ok(b) =>
        if b >= 48 and b <= 57 { b.to_u64() - 48 }
        else if b >= 65 and b <= 90 { b.to_u64() - 55 }
        else if b == 95 { 36 }
        else { 37 }
    Err(_) => 37
}

snapshot : Model -> Str
snapshot = |m| {
    seed = m.seed + 10000000000
    "M1${seed.to_str()}${digit(m.choice + 10 * (m.stake - 1))}${digit(m.pick)}${m.logbook}"
}

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    if n < 15 or n > 27 or n % 2 != 1 {
        init(0)
    } else {
        ids = List.map_with_index(List.repeat("", (n - 15) / 2), |_v, i| i)
        replay = List.fold(ids, init(seed_value(bytes)), |m, i| {
            code = number(bytes, 15 + i * 2)
            chosen = select_full(m, code % 10, number(bytes, 16 + i * 2), code / 10 + 1)
            update(chosen, 1, "x")
        })
        head_code = number(bytes, 13)
        candidate = select_full(replay, head_code % 10, number(bytes, 14), head_code / 10 + 1)
        if snapshot(candidate) == s { candidate } else { init(0) }
    }
}

expect !covers(1, 0, 0) and !covers(3, 0, 0) and covers(7, 0, 0)
expect covers(8, 32, 36) and covers(8, 32, 33) and !covers(8, 32, 34)
expect covers(9, 11, 34) and !covers(9, 10, 34) and covers(6, 2, 25)
expect {
    pockets = List.map_with_index(List.repeat("", 37), |_v, i| i)
    kinds = List.map_with_index(List.repeat("", 10), |_v, i| i)
    List.all(kinds, |c| {
        hits = List.keep_if(pockets, |n| covers(c, options(c) - 1, n))
        List.len(hits) * (profit(c) + 1) == 36
    })
}
expect play(init(0), "aaas").pick == 36 and play(init(0), "x").chips == 5
expect play(init(0), "zx").chips == 4 and play(init(0), "zzx").chips == 3 and play(init(0), "zzzx").chips == 5
expect spin({ ..init(0), chips: 2, stake: 3 }).chips == 0
expect restore(snapshot(play(init(0), "zz"))) == play(init(0), "zz")
expect restore(snapshot(play(init(0), "zzxdx"))) == play(init(0), "zzxdx")

finish = play(init(0), "dxxxaxxax")
expect finish.rounds == 6 and finish.chips == 22 and outcome(finish) == "won"
expect Str.contains(records(finish), "\"score\":22")
expect update(finish, 0, "tick") == finish and play(finish, "axdz") == finish
expect update(finish, 1, "reset") == init(0)
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}xx") == init(0)
expect restore("bad") == init(0) and restore("ZZ1000000000000") == init(0)
expect {
    pending = play(init(2147483645), "axdaw")
    restore(snapshot(pending)) == pending and update(pending, 1, "reset") == init(2147483645)
}
expect update(init(1), 1, "tick") == init(1) and update(init(0), 1, "?") == init(0)

expect finish.pocket == 1 and finish.trail == " 22 26 17 14 12 1"
