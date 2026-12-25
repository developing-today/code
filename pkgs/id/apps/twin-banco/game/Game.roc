# Twin Banco. The cards follow the standard third-card tableau.
# A Bank win on six returns a Bank stake without profit.
import lib.RocText
import rng.Rng
import kit.Tape

Model : {
    seed : U64, rng : U64, chips : U64, rounds : U64,
    player : List(U64), bank : List(U64), trail : Str,
    choice : U64, pick : U64, status : Str, logbook : Str,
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

# A fresh single deck per hand. Pull a uniform index from the
# shrinking pool for each card and reserve the same count every hand.
Shoe : { pool : List(U64), cards : List(U64), rng : U64 }

shoe : U64, U64 -> Shoe
shoe = |rng, count| {
    pool = List.map_with_index(List.repeat("", 52), |_v, i| i)
    initial = { pool: pool, cards: [], rng: rng }
    List.fold(List.repeat("", count), initial, |s, _v| {
        pick = Rng.park_miller_sample(s.rng, List.len(s.pool))
        card = (List.get(s.pool, pick.index) ?? 0)
        {
            rng: pick.rng,
            cards: List.append(s.cards, card),
            pool: List.keep_if(s.pool, |c| c != card),
        }
    })
}

face : U64 -> Str
face = |c| {
    rank = text_at(["A", "2", "3", "4", "5", "6", "7", "8", "9", "T", "J", "Q", "K"], c % 13)
    suit = text_at(["C", "D", "H", "S"], c / 13)
    "${rank}${suit}"
}

faces : List(U64) -> Str
faces = |cards| Str.join_with(List.map(cards, face), " ")

init : U64 -> Model
init = |seed| {
    seed: seed % 2147483646, rng: seed % 2147483646 + 1, chips: 6, rounds: 0,
    player: [], bank: [], trail: "", choice: 0, pick: 0,
    status: "Predict the higher hand.", logbook: "",
}

pips : U64 -> U64
pips = |c| if c % 13 >= 9 { 0 } else { c % 13 + 1 }

points : List(U64) -> U64
points = |cards| List.fold(cards, 0, |sum, c| (sum + pips(c)) % 10)

bank_draw : U64, Bool, U64 -> Bool
bank_draw = |total, drew, third|
    if !drew { total < 6 }
    else if total <= 2 { Bool.True }
    else if total == 3 { third != 8 }
    else if total == 4 { third >= 2 and third <= 7 }
    else if total == 5 { third >= 4 and third <= 7 }
    else { total == 6 and (third == 6 or third == 7) }

name : U64 -> Str
name = |n| text_at(["Player", "Bank", "Tie"], n)

# A tie returns either side's stake. A correct tie call returns nine
# units including the stake. All displayed gains are net changes.
multiple : U64, U64, U64 -> U64
multiple = |bet, winner, bank_pts|
    if winner == 2 { if bet == 2 { 9 } else { 1 } }
    else if bet != winner { 0 }
    else if winner == 1 and bank_pts == 6 { 1 }
    else { 2 }

deal : Model -> Model
deal = |m| {
    hand = shoe(m.rng, 6)
    c = hand.cards
    p = [(List.get(c, 0) ?? 0), (List.get(c, 2) ?? 0)]
    b = [(List.get(c, 1) ?? 0), (List.get(c, 3) ?? 0)]
    natural = points(p) >= 8 or points(b) >= 8
    draw_p = !natural and points(p) < 6
    draw_b = !natural and bank_draw(points(b), draw_p, pips((List.get(c, 4) ?? 0)))
    player = if draw_p { List.append(p, (List.get(c, 4) ?? 0)) } else { p }
    bank = if draw_b { List.append(b, (List.get(c, if draw_p { 5 } else { 4 }) ?? 0)) } else { b }
    winner = if points(player) > points(bank) { 0 } else if points(bank) > points(player) { 1 } else { 2 }
    mark = text_at(["P", "B", "T"], winner)
    stake = m.pick + 1
    paid = stake * multiple(m.choice, winner, points(bank))
    chips = m.chips - stake + paid
    gain = if paid > stake { paid - stake } else { 0 }
    delta = if paid == 0 { "-${stake.to_str()}" } else if gain == 0 { "push" } else { "+${gain.to_str()}" }
    label = if natural { "Natural " } else { "" }
    {
        ..m, player: player, bank: bank, chips: chips, rounds: m.rounds + 1, rng: hand.rng,
        pick: if chips < 2 { 0 } else { m.pick },
        status: "${label}${name(winner)} / ${name(m.choice)} ${delta}",
        trail: "${m.trail}${mark}",
        logbook: "${m.logbook}${digit(m.choice)}${digit(m.pick)}",
    }
}

select_at : Model, U64, U64 -> Model
select_at = |m, choice, pick|
    if choice > 2 or pick > 1 or pick >= m.chips or outcome(m) != "in_progress" { m }
    else { { ..m, choice: choice, pick: pick } }

update : Model, U64, Str -> Model
update = |m, _pid, ev|
    if ev == "reset" { init(m.seed) }
    else if ev == "next" and outcome(m) != "in_progress" { init(m.seed + 1) }
    else if outcome(m) != "in_progress" { m }
    else if ev == "a" or ev == "player" or ev == "left" { select_at(m, 0, m.pick) }
    else if ev == "d" or ev == "bank" or ev == "right" { select_at(m, 1, m.pick) }
    else if ev == "w" or ev == "tie" or ev == "up" { select_at(m, 2, m.pick) }
    else if ev == "s" or ev == "stake" or ev == "down" { select_at(m, m.choice, 1 - m.pick) }
    else if ev == "x" or ev == "deal" or ev == "enter" or ev == " " { deal(m) }
    else { m }

show : List(U64) -> Str
show = |cards| if List.is_empty(cards) { "-\n?? ??" } else { "${points(cards).to_str()}\n${faces(cards)}" }

view : Model -> Str
view = |m| {
    head = "TWIN BANCO  ${m.rounds.to_str()}/6  Play chips ${m.chips.to_str()}"
    table = "Player ${show(m.player)}\nBank ${show(m.bank)}\nTrail ${m.trail}"
    stake = m.pick + 1
    result = outcome(m)
    info = if result == "in_progress" { "Bet ${name(m.choice)} x${stake.to_str()}  Bank 6 pushes" } else { "${result}! [Next] new shoe  [Reset] replay" }
    need = if m.chips > 6 { "ahead by ${(m.chips - 6).to_str()}" } else { "need ${(7 - m.chips).to_str()} more to win" }
    last = if result == "in_progress" and m.rounds == 5 { "  LAST DEAL!" } else { "" }
    "${head}\n${table}\n${m.status}\n${info}  Goal >6: ${need}${last}\n[Player][Bank][Tie] pick  [Stake] 1/2  [Deal] deal\nA/D/W pick  S stake  X/enter deal"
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
    "{\"chips\":${chips},\"rounds\":${rounds},\"app_result\":{\"app_id\":\"twin-banco\",\"result_kind\":\"completion\",\"players\":[\"guest\"],\"outcome\":\"${result}\",\"score\":${chips},\"summary\":\"${chips} fictional chips, ${result}\"}}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |acc, b| update(acc, 1, b))

seed_value : List(U8) -> U64
seed_value = |bytes| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 2, len: 11 }))) {
    Ok(n) => if n >= 10000000000 { n - 10000000000 } else { 0 }
    Err(_) => 0
}

# Save the two current selectors plus two digits per committed action.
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
    "B1${seed.to_str()}${digit(m.choice)}${digit(m.pick)}${m.logbook}"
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
            chosen = select_at(m, number(bytes, 15 + i * 2), number(bytes, 16 + i * 2))
            update(chosen, 1, "x")
        })
        candidate = select_at(replay, number(bytes, 13), number(bytes, 14))
        if snapshot(candidate) == s { candidate } else { init(0) }
    }
}

expect points([0, 9, 12]) == 1 and points([7, 4]) == 3
expect !bank_draw(3, Bool.True, 8) and bank_draw(3, Bool.True, 9)
expect bank_draw(6, Bool.True, 7) and !bank_draw(6, Bool.False, 7)
expect multiple(1, 1, 6) == 1 and multiple(2, 2, 7) == 9 and multiple(0, 2, 7) == 1
expect play(init(0), "dsx").chips == 8 and play(init(0), "sxs").chips == 4
expect play(init(0), "x").player == [14, 36, 0] and play(init(0), "x").bank == [39, 18]

finish = play(init(0), "dxaxdxaxdxax")
expect finish.rounds == 6 and finish.chips == 12 and outcome(finish) == "won"
expect Str.contains(records(finish), "\"score\":12")
expect update(finish, 0, "tick") == finish and play(finish, "axdz") == finish
expect update(finish, 1, "reset") == init(0)
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}xx") == init(0)
expect restore("bad") == init(0) and restore("ZZ1000000000000") == init(0)
expect {
    pending = play(init(2147483645), "wxw")
    restore(snapshot(pending)) == pending and update(pending, 1, "reset") == init(2147483645)
}
expect update(init(1), 1, "tick") == init(1) and update(init(0), 1, "?") == init(0)

expect finish.trail == "BPBPBP"
expect update(finish, 1, "next") == init(1) and update(init(0), 1, "next") == init(0)
expect update(init(0), 1, "bank") == update(init(0), 1, "d")
expect update(init(0), 1, "deal") == update(init(0), 1, "x")
expect Str.contains(view(init(0)), "[Deal]") and Str.contains(view(finish), "[Next]")
