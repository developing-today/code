# Five hands, two chips per hand. A natural wins three chips.
import lib.RocText
import lib.Pointer
import lib.RocJson
import rng.Rng
import kit.Tape

Model : {
    seed : U64, rng : U64, chips : U64, rounds : U64,
    player : List(U64), dealer : List(U64), reserve : List(U64),
    active : Bool, status : Str, logbook : Str, shoe : U64,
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
    seed: seed % 2147483646, rng: seed % 2147483646 + 1, chips: 10, rounds: 0,
    player: [], dealer: [], reserve: [], active: Bool.False,
    status: "Get closer to 21 than the dealer.", logbook: "", shoe: 0,
}

# Count aces as one, then promote exactly one ace when it fits.
total : List(U64) -> U64
total = |hand| {
    low = List.fold(hand, 0, |n, c| n + (if c % 13 >= 9 { 10 } else { c % 13 + 1 }))
    if low <= 11 and List.any(hand, |c| c % 13 == 0) { low + 10 } else { low }
}

stake : Model -> U64
stake = |m| 2 + m.shoe

soft : List(U64) -> Bool
soft = |hand| {
    low = List.fold(hand, 0.U64, |n, c| n + (if c % 13 >= 9 { 10 } else { c % 13 + 1 }))
    low <= 11 and List.any(hand, |c| c % 13 == 0)
}

natural : List(U64) -> Bool
natural = |hand| List.len(hand) == 2 and total(hand) == 21

settle : Model, U64 -> Model
settle = |m, wager| {
    p = total(m.player)
    dealer =
        if p > 21 or natural(m.player) { m.dealer }
        else { List.fold(m.reserve, m.dealer, |hand, c| if total(hand) < 17 { List.append(hand, c) } else { hand }) }
    d = total(dealer)
    both = natural(m.player) and natural(dealer)
    lost = p > 21 or (d <= 21 and d > p)
    push = both or (p == d and !natural(m.player) and !natural(dealer))
    gain = if natural(m.player) { wager + 1 } else { wager }
    chips = if push { m.chips } else if lost { m.chips - wager } else { m.chips + gain }
    status =
        if push { "Push / wager returned" }
        else if p > 21 { "Bust  -${wager.to_str()}" }
        else if lost { "Dealer wins  -${wager.to_str()}" }
        else if natural(m.player) { "Blackjack!  +${gain.to_str()}" }
        else if d > 21 { "Dealer bust  +${gain.to_str()}" }
        else { "You win  +${gain.to_str()}" }
    {
        ..m, rounds: m.rounds + 1, dealer: dealer, reserve: [], status: status,
        active: Bool.False, chips: chips,
    }
}

# Eleven cards is the longest possible non-busted player hand:
# four aces, four twos and three threes already total 21.
deal : Model -> Model
deal = |m| {
    hand = shoe(m.rng, 22)
    c = hand.cards
    player = [(List.get(c, 0) ?? 0), (List.get(c, 2) ?? 0)]
    dealer = [(List.get(c, 1) ?? 0), (List.get(c, 3) ?? 0)]
    next = {
        ..m, active: Bool.True, rng: hand.rng, player: player, dealer: dealer,
        reserve: List.drop_first(c, 4), status: "Stake ${stake(m).to_str()} / dealer stands on 17",
        logbook: "${m.logbook}x",
    }
    if natural(player) or natural(dealer) { settle(next, stake(m)) } else { next }
}

can_double : Model -> Bool
can_double = |m| m.active and List.len(m.player) == 2 and m.chips >= 2 * stake(m)

## On-screen buttons (last view line): deal/hit, stand, double, surrender.
button_key : U64 -> Str
button_key = |x|
    if x < 13 { "x" }
    else if x < 23 { "z" }
    else if x < 34 { "d" }
    else if x < 48 { "s" }
    else if x < 56 { "reset" }
    else { "" }

pointer : Model, Str -> Model
pointer = |m, key| match RocJson.decode(key) {
    Ok(doc) => {
        tap = Pointer.read(doc)
        if tap.release and tap.is_click and tap.button == "primary" and (tap.y == 7 or tap.y == 8) {
            update(m, 1, button_key(tap.x))
        } else { m }
    }
    Err(_) => m
}

update : Model, U64, Str -> Model
update = |m, _pid, ev|
    if Str.contains(ev, "{") { pointer(m, ev) }
    else if ev == "reset" { init(m.seed) }
    else if outcome(m) != "in_progress" {
        # Next shoe: stake rises by one chip each shoe, chips carry over.
        if ev == "n" and m.chips >= stake(m) + 1 {
            { ..m, shoe: m.shoe + 1, rounds: 0, active: Bool.False, player: [], dealer: [], reserve: [],
              status: "Shoe ${(m.shoe + 2).to_str()} / stake ${(stake(m) + 1).to_str()} a hand", logbook: "${m.logbook}n" }
        } else { m }
    }
    else if !m.active { if ev == "x" { deal(m) } else { m } }
    else if ev == "s" and List.len(m.player) == 2 {
        { ..m, rounds: m.rounds + 1, active: Bool.False, reserve: [], chips: m.chips - stake(m) / 2,
          status: "Surrender  -${(stake(m) / 2).to_str()}", logbook: "${m.logbook}s" }
    }
    else if ev == "z" { settle({ ..m, logbook: "${m.logbook}z" }, stake(m)) }
    else if ev == "x" or (ev == "d" and can_double(m)) {
        player = List.append(m.player, (List.get(m.reserve, 0) ?? 0))
        hit = {
            ..m, player: player, reserve: List.drop_first(m.reserve, 1),
            logbook: "${m.logbook}${ev}",
        }
        if ev == "d" { settle(hit, 2 * stake(m)) }
        else if total(player) >= 21 { settle(hit, stake(m)) }
        else { hit }
    } else { m }

view : Model -> Str
view = |m| {
    head = "VELVET 21  shoe ${(m.shoe + 1).to_str()}  ${m.rounds.to_str()}/5  Play chips ${m.chips.to_str()}"
    empty = List.is_empty(m.player)
    visible = if m.active { [(List.get(m.dealer, 0) ?? 0)] } else { m.dealer }
    d_label = if empty { "-" } else if m.active { "?" } else { total(visible).to_str() }
    d_cards = if empty { "?? ??" } else if m.active { "${faces(visible)} ??" } else { faces(visible) }
    p_label = if empty { "-" } else if soft(m.player) and m.active { "${total(m.player).to_str()} soft" } else { total(m.player).to_str() }
    p_cards = if empty { "?? ??" } else { faces(m.player) }
    table = "Dealer ${d_label}\n${d_cards}\nYou ${p_label}\n${p_cards}"
    result = outcome(m)
    prompt =
        if result != "in_progress" and m.chips >= stake(m) + 1 { "${result}  N next shoe (stake ${(stake(m) + 1).to_str()})  reset to replay" }
        else if result != "in_progress" { "${result}  reset to replay" }
        else if !m.active { "X deal for ${stake(m).to_str()} chips   Goal >10" }
        else if can_double(m) { "X hit  Z stand  D double for ${(2 * stake(m)).to_str()}  S surrender" }
        else { "X hit  Z stand  S surrender" }
    "${head}\n${table}\n${m.status}\n${prompt}\n[Deal/Hit X] [Stand Z] [Double D] [Surrender S] [Reset]"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

outcome : Model -> Str
outcome = |m|
    if m.rounds < 5 and m.chips >= stake(m) { "in_progress" }
    else if m.chips > 10 { "won" }
    else if m.chips == 10 { "draw" }
    else { "lost" }

records : Model -> Str
records = |m| {
    result = outcome(m)
    chips = m.chips.to_str()
    rounds = m.rounds.to_str()
    "{\"chips\":${chips},\"rounds\":${rounds},\"shoe\":${m.shoe.to_str()},\"stake\":${stake(m).to_str()},\"app_result\":{\"app_id\":\"velvet-twenty-one\",\"result_kind\":\"completion\",\"players\":[\"guest\"],\"outcome\":\"${result}\",\"score\":${chips},\"summary\":\"${chips} fictional chips, ${result}\"}}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |acc, b| update(acc, 1, b))

seed_value : List(U8) -> U64
seed_value = |bytes| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 2, len: 11 }))) {
    Ok(n) => if n >= 10000000000 { n - 10000000000 } else { 0 }
    Err(_) => 0
}

# Successful commands only. Each deal has at most nine hits and
# one stand. Invalid and trailing events cannot enter a canonical log.
snapshot : Model -> Str
snapshot = |m| {
    seed = m.seed + 10000000000
    "V1${seed.to_str()}${m.logbook}"
}

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    if List.len(bytes) < 13 or List.len(bytes) > 240 {
        init(0)
    } else {
        candidate = play(init(seed_value(bytes)), RocText.text_of(List.drop_first(bytes, 13)))
        if snapshot(candidate) == s { candidate } else { init(0) }
    }
}

expect total([0, 13, 8]) == 21 and total([0, 13, 8, 9]) == 21 and total([9, 10, 11]) == 30
expect natural([0, 12]) and !natural([0, 13, 8])
expect play(init(0), "xd").chips == 6 and play(init(0), "xxd") == play(init(0), "xx")
expect play(init(0), "xxx").chips == 8 and play(init(0), "z") == init(0)
expect {
    first = play(init(0), "x")
    Str.contains(view(first), "AS ??") and !Str.contains(view(first), "6D") and total(first.player) == 12
}
expect {
    first = play(init(0), "x")
    both = { ..first, player: [0, 12], dealer: [13, 25] }
    settle(both, 2).chips == 10 and settle({ ..both, dealer: [1, 2] }, 2).chips == 13
}

finish = play(init(0), "xxzxzxzxzxz")
expect finish.rounds == 5 and finish.chips == 10 and outcome(finish) == "draw"
expect Str.contains(records(finish), "\"score\":10")
expect update(finish, 0, "tick") == finish and play(finish, "axdz") == finish
expect update(finish, 1, "reset") == init(0)
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}xx") == init(0)
expect restore("bad") == init(0) and restore("ZZ1000000000000") == init(0)
expect {
    pending = play(init(2147483645), "x")
    restore(snapshot(pending)) == pending and update(pending, 1, "reset") == init(2147483645)
}
expect update(init(1), 1, "tick") == init(1) and update(init(0), 1, "?") == init(0)

# Lane QY oracles: surrender, next shoe at higher stake, buttons.
expect play(init(0), "xs").chips == 9 and play(init(0), "xs").rounds == 1 and !play(init(0), "xs").active
expect {
    shoe2 = play(finish, "n")
    shoe2.shoe == 1 and shoe2.rounds == 0 and stake(shoe2) == 3 and restore(snapshot(play(shoe2, "xz"))) == play(shoe2, "xz")
}
expect update(init(0), 1, Pointer.click("primary", 2, 7)) == play(init(0), "x")
expect Str.contains(view(init(0)), "[Surrender S]") and soft([0, 5]) and !soft([9, 5])
