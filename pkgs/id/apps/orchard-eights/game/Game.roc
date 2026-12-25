# Wild eights among the orchard rows. Card = rank * 4 + suit.
import kit.Tape
import lib.RocJson

Model : {
    seed : U64, pos : U64, choice : U64, journal : Str,
    hand : List(U64), fox : List(U64), stock : List(U64),
    top : U64, active : U64, turn : U64, phase : Str, reply : Str, points : U64, streak : U64,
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

at : List(U64), U64 -> U64
at = |cards, i| match List.get(cards, i) {
    Ok(card) => card
    Err(_) => 0
}

put : List(U64), U64, U64 -> List(U64)
put = |cards, i, card| match List.set(cards, i, card) {
    Ok(changed) => changed
    Err(_) => cards
}

# In-place permutation by descending prefix. Deal zero is the fixed
# teaching deal, while the other 63 seeds drive Fisher-Yates swaps.
shuffle : List(U64), U64 -> List(U64)
shuffle = |cards, seed| {
    order = List.map_with_index(cards, |_v, i| List.len(cards) - 1 - i)
    dealt = List.fold(order, { pile: cards, rng: seed }, |prev, i| {
        rng = (prev.rng * 48271 + 31) % 2147483647
        j = rng % (i + 1)
        swapped = put(put(prev.pile, i, at(prev.pile, j)), j, at(prev.pile, i))
        { pile: swapped, rng: rng }
    })
    if seed == 0 { cards } else { dealt.pile }
}

char_at : List(U8), U64 -> Str
char_at = |bytes, i| match List.get(bytes, i) {
    Ok(b) => match Str.from_utf8([b]) {
        Ok(s) => s
        Err(_) => ""
    }
    Err(_) => ""
}

suit : U64 -> Str
suit = |i| char_at(Str.to_utf8("HDCS"), i % 4)

face : U64 -> Str
face = |card| {
    rank = char_at(Str.to_utf8("-A23456789TJQKA"), card / 4)
    if card == 0 { "--" } else { "${rank}${suit(card)}" }
}

symbol : U64 -> Str
symbol = |i| char_at(Str.to_utf8("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"), i)

number : List(U8), U64 -> U64
number = |bytes, i| match List.get(bytes, i) {
    Ok(b) =>
        if b >= 65 and b <= 90 { b.to_u64() - 65 }
        else if b >= 97 and b <= 122 { b.to_u64() - 71 }
        else if b >= 48 and b <= 57 { b.to_u64() + 4 }
        else if b == 45 { 62 }
        else if b == 95 { 63 }
        else { 64 }
    Err(_) => 64
}

# Break after eight cards so the terminal view stays compact.
rack : Model, U64 -> Str
rack = |m, row| {
    labels = List.map_with_index(m.hand, |card, i|
        if i / 8 != row { "" }
        else if i == m.pos { ">${face(card)}" }
        else if fits(m, card) { "*${face(card)}" }
        else { " ${face(card)}" }
    )
    List.fold(labels, "", |acc, label| "${acc}${label}")
}

remove : List(U64), U64 -> List(U64)
remove = |cards, card| List.keep_if(cards, |c| c != card)


init : U64 -> Model
init = |seed| {
    deal = seed % 64
    cards = shuffle([
        8, 13, 18, 23, 33, 9, 14, 19, 21, 35, 4,
        5, 6, 7, 10, 11, 12, 15, 16, 17, 20, 22, 32, 34,
    ], deal)
    top = at(cards, 10)
    {
        seed: deal, pos: 0, choice: 0, journal: "",
        hand: List.map([0, 1, 2, 3, 4], |i| at(cards, i)),
        fox: List.map([5, 6, 7, 8, 9], |i| at(cards, i)),
        stock: List.drop_first(cards, 11), top: top, active: top % 4,
        turn: 0, phase: "in_progress", reply: "You open", points: 0, streak: 0,
    }
}

position : Model, U64, U64 -> Model
position = |m, pos, choice|
    if m.phase == "in_progress" and pos < List.len(m.hand) and choice < 4 {
        { ..m, pos: pos, choice: choice }
    } else { m }

fits : Model, U64 -> Bool
fits = |m, card| card / 4 == 8 or card / 4 == m.top / 4 or card % 4 == m.active

blocked : Model -> Bool
blocked = |m| !List.any(m.hand, |c| fits(m, c))

# The fox saves wild cards and calls the suit of its next card.
answer : Model -> Model
answer = |m| {
    plain = List.keep_if(m.fox, |c| c / 4 != 8 and fits(m, c))
    wild = List.keep_if(m.fox, |c| c / 4 == 8)
    card = at(List.concat(plain, wild), 0)
    if card != 0 {
        left = remove(m.fox, card)
        active = if card / 4 == 8 { at(left, 0) % 4 } else { card % 4 }
        phase = if List.len(left) == 0 { "lost" } else { "in_progress" }
        { ..m, fox: left, top: card, active: active, reply: "Fox ${face(card)}", phase: phase }
    } else if List.len(m.stock) > 0 {
        {
            ..m, fox: List.append(m.fox, at(m.stock, 0)), stock: List.drop_first(m.stock, 1),
            reply: "Fox drew",
        }
    } else {
        n = List.len(m.hand)
        f = List.len(m.fox)
        phase =
            if !blocked(m) { "in_progress" }
            else if n < f { "won" }
            else if n > f { "lost" }
            else { "draw" }
        { ..m, phase: phase, reply: "Fox passed" }
    }
}

commit : Model, Str -> Model
commit = |m, key| {
    journal = "${m.journal}${key}${symbol(m.pos)}${symbol(m.choice)}"
    card = at(m.hand, m.pos)
    next = { ..m, journal: journal, turn: m.turn + 1 }
    if key == "x" and fits(m, card) {
        left = remove(m.hand, card)
        pos = if m.pos < List.len(left) { m.pos } else { 0 }
        active = if card / 4 == 8 { m.choice } else { card % 4 }
        streak = m.streak + 1
        gained = 10 + (if card / 4 == 8 { 15 } else { 0 }) + (if streak >= 3 { 5 } else { 0 })
        played = { ..next, hand: left, pos: pos, top: card, active: active, points: m.points + gained, streak: streak }
        if List.len(left) == 0 {
            { ..played, phase: "won", reply: "Basket empty" }
        } else { answer(played) }
    } else if key == "z" and blocked(m) {
        if List.len(m.stock) > 0 {
            drawn = List.append(m.hand, at(m.stock, 0))
            answer({ ..next, hand: drawn, pos: List.len(m.hand), stock: List.drop_first(m.stock, 1), streak: 0 })
        } else { answer({ ..next, streak: 0 }) }
    } else { m }
}

update : Model, U64, Str -> Model
update = |m, _pid, key| {
    n = List.len(m.hand)
    if Str.starts_with(key, "{") { button(m, key) }
    else if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if key == "a" { { ..m, pos: (m.pos + n - 1) % n } }
    else if key == "d" { { ..m, pos: (m.pos + 1) % n } }
    else if key == "w" { { ..m, choice: (m.choice + 1) % 4 } }
    else { commit(m, key) }
}

# On-screen buttons: clicking a card selects it; the bottom row maps
# to the same keys as the keyboard, so button play replays identically.
button : Model, Str -> Model
button = |m, raw| {
    match RocJson.decode(raw) {
        Ok(doc) => {
            is_click = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release" and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
            x = RocJson.get_number_u64_or(doc, "x", 255)
            y = RocJson.get_number_u64_or(doc, "y", 255)
            if !is_click {
                m
            } else if y >= 3 and y <= 5 {
                pick = (y - 3) * 8 + x / 3
                if pick < List.len(m.hand) { position(m, pick, m.choice) } else { m }
            } else if y == 9 {
                key = if x < 5 { "a" }
                    else if x < 10 { "d" }
                    else if x < 18 { "w" }
                    else if x < 26 { "x" }
                    else if x < 34 { "z" }
                    else if x < 43 { "reset" }
                    else { "" }
                if key == "" { m } else { update(m, 1, key) }
            } else { m }
        }
        Err(_) => m
    }
}

score : Model -> U64
score = |m| m.points + (if m.phase == "won" { 100 + 10 * List.len(m.fox) + List.len(m.stock) } else { 0 })

view : Model -> Str
view = |m| {
    title = "ORCHARD EIGHTS    Turn ${m.turn.to_str()}  ${score(m).to_str()} pts"
    table = "Top ${face(m.top)}  Suit ${suit(m.active)}  Wild ${suit(m.choice)}"
    stock = "Fox ${List.len(m.fox).to_str()}${if List.len(m.fox) == 1 { " (one card!)" } else { "" }}  Stock ${List.len(m.stock).to_str()}  Streak ${m.streak.to_str()}"
    cards = "${rack(m, 0)}\n${rack(m, 1)}\n${rack(m, 2)}"
    hint =
        if m.phase != "in_progress" { "${m.phase} +${score(m).to_str()}  reset" }
        else if blocked(m) { if List.len(m.stock) == 0 { "z pass" } else { "z draw" } }
        else if fits(m, at(m.hand, m.pos)) { "x play" }
        else { "Match rank/suit" }
    "${title}\n${table}\n${stock}\n${cards}\n${m.reply}   ${hint}\na/d or tap card  w call suit for 8  (* = playable)\nx play   z draw if blocked\n[<]  [>]  [suit]  [play]  [draw]  [reset]"
}

records : Model -> Str
records = |m|
    "{\"turn\":${m.turn.to_str()},\"hand\":${List.len(m.hand).to_str()},\"rival\":${List.len(m.fox).to_str()},\"score\":${score(m).to_str()},\"app_result\":{\"app_id\":\"orchard-eights\",\"result_kind\":\"match\",\"players\":[\"grower\",\"fox\"],\"score\":${score(m).to_str()},\"outcome\":\"${m.phase}\",\"summary\":\"Orchard Eights ${m.phase} in ${m.turn.to_str()} turns\"}}"

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

# Two-byte version, one byte each for deal, cursor and choice. Each
# journal entry stores the legal input and the pre-action selection.
snapshot : Model -> Str
snapshot = |m| "E2${symbol(m.seed)}${symbol(m.pos)}${symbol(m.choice)}${m.journal}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 5 or n > 116 or n % 3 != 2 {
        init(0)
    } else {
        steps = List.map_with_index(bytes, |_b, i| i)
        replay = List.fold(steps, init(number(bytes, 2)), |m, i|
            if i >= 5 and i % 3 == 2 {
                prior = position(m, number(bytes, i + 1), number(bytes, i + 2))
                update(prior, 1, char_at(bytes, i))
            } else {
                m
            }
        )
        candidate = position(replay, number(bytes, 3), number(bytes, 4))
        if snapshot(candidate) == text { candidate } else { init(0) }
    }
}

play : Model, Str -> Model
play = |start, tape| Tape.play(start, tape, |m, key| update(m, 1, key))

expect update(init(5), 1, "?") == init(5) and play(init(0), "da") == init(0)
expect update(init(39), 1, "reset") == init(39) and restore("wrong") == init(0)
expect restore("E2???") == init(0) and restore("E2ABA?xx?") == init(0)
expect List.all([0, 1, 13, 31, 63], |seed| {
    mid = play(init(seed), "dxwda")
    restore(snapshot(mid)) == mid
})
expect won.phase == "won" and restore(snapshot(won)) == won
expect play(won, "awdxxz") == won and update(won, 1, "reset") == init(0)
expect restore("${snapshot(won)}xAA") == init(0)

won = play(init(0), "xxxxx")
expect won.turn == 5 and score(won) == 203 and List.len(won.fox) == 1 and won.hand == []
expect play(init(0), "z") == init(0)
expect play(init(0), "dx") == play(init(0), "d")
expect play(init(0), "x").top == 9
expect {
    m = init(0)
    stuck = { ..m, hand: [13], fox: [18], stock: [] }
    update(stuck, 1, "z").phase == "draw"
}
expect {
    m = init(0)
    after = play({ ..m, hand: [33, 8], fox: [18, 19] }, "wx")
    after.active == 1 and after.top == 33 and List.len(after.fox) == 3
}

# Buttons: tapping a card selects it, the bottom row plays/draws/resets
# exactly like the keys; other clicks do nothing.
click_at : Str, Str -> Str
click_at = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
expect update(init(0), 1, click_at("7", "3")).pos == 2
expect update(init(0), 1, click_at("20", "9")) == play(init(0), "x")
expect update(play(init(0), "x"), 1, click_at("37", "9")) == init(0)
expect update(init(0), 1, click_at("7", "0")) == init(0)
expect Str.contains(view(init(0)), "[play]") and Str.contains(view(init(0)), "pts")
# Live points: a play scores at once, a wild scores extra, streak pays.
expect play(init(0), "x").points == 10 and play(init(0), "xxxx").points == 50
