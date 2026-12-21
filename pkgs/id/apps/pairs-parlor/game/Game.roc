# Pairs Parlor. Every player shares one cursor and one visible table.
Model : {
    seed : U64, pos : U64, choice : U64, journal : Str,
    cards : List(U64), turn : U64, rose : U64, teal : U64,
    player : Str, missed : Bool, phase : Str,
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

init : U64 -> Model
init = |seed| {
    deal = seed % 64
    cards = shuffle([5, 15, 34, 48, 15, 9, 48, 22, 22, 5, 34, 9], deal)
    {
        seed: deal, pos: 0, choice: 12, journal: "", cards: cards,
        turn: 0, rose: 0, teal: 0, player: "rose", missed: Bool.False, phase: "in_progress",
    }
}

# A pending miss stays face up and locks the cursor until handoff.
# The first flip is already recorded, so loading cannot change it.
position : Model, U64, U64 -> Model
position = |m, pos, choice|
    if m.phase == "in_progress" and !m.missed and pos < 12 and choice == m.choice {
        { ..m, pos: pos }
    } else { m }

finish : Model -> Model
finish = |m|
    if m.rose + m.teal < 6 and m.turn < 36 {
        m
    } else {
        phase = if m.rose > m.teal { "rose" } else if m.teal > m.rose { "teal" } else { "draw" }
        { ..m, phase: phase }
    }

flip : Model -> Model
flip = |m| {
    journal = "${m.journal}x${symbol(m.pos)}${symbol(m.choice)}"
    card = at(m.cards, m.pos)
    if m.missed {
        player = if m.player == "rose" { "teal" } else { "rose" }
        { ..m, journal: journal, player: player, missed: Bool.False, choice: 12 }
    } else if card == 0 or m.choice == m.pos {
        m
    } else if m.choice == 12 {
        { ..m, journal: journal, choice: m.pos }
    } else if card == at(m.cards, m.choice) {
        cards = put(put(m.cards, m.choice, 0), m.pos, 0)
        rose = if m.player == "rose" { m.rose + 1 } else { m.rose }
        teal = if m.player == "teal" { m.teal + 1 } else { m.teal }
        finish({
            ..m, journal: journal, cards: cards, choice: 12, turn: m.turn + 1,
            rose: rose, teal: teal,
        })
    } else {
        finish({ ..m, turn: m.turn + 1, missed: Bool.True, journal: journal })
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, key| {
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if key == "x" { flip(m) }
    else if m.missed { m }
    else if key == "a" { { ..m, pos: 4 * (m.pos / 4) + ((m.pos + 3) % 4) } }
    else if key == "d" { { ..m, pos: 4 * (m.pos / 4) + ((m.pos + 1) % 4) } }
    else if key == "w" { { ..m, pos: (m.pos + 8) % 12 } }
    else if key == "s" { { ..m, pos: (m.pos + 4) % 12 } }
    else { m }
}

row : Model, U64 -> Str
row = |m, y|
    List.fold([0, 1, 2, 3], "", |s, x| {
        i = 4 * y + x
        card = at(m.cards, i)
        mark = if i == m.pos { ">" } else { " " }
        label = if card == 0 or i == m.choice or (m.missed and i == m.pos) { face(card) } else { "##" }
        "${s}${mark}${label}  "
    })

view : Model -> Str
view = |m| {
    title = "PAIRS PARLOR   Rose ${m.rose.to_str()}  Teal ${m.teal.to_str()}"
    table = "${row(m, 0)}\n${row(m, 1)}\n${row(m, 2)}"
    hint =
        if m.phase != "in_progress" { "Result ${m.phase}  reset" }
        else if m.missed { "Miss! x hand over" }
        else if m.choice == 12 { "${m.player} picks first" }
        else { "${m.player} picks second" }
    "${title}\n${table}\n${hint}   ${m.turn.to_str()}/36\nMatch a pair to go again.\nwasd move  x flip or hand over"
}

records : Model -> Str
records = |m|
    "{\"turn\":${m.turn.to_str()},\"rose\":${m.rose.to_str()},\"teal\":${m.teal.to_str()},\"app_result\":{\"app_id\":\"pairs-parlor\",\"result_kind\":\"match\",\"players\":[\"rose\",\"teal\"],\"outcome\":\"${m.phase}\",\"summary\":\"Rose ${m.rose.to_str()}, Teal ${m.teal.to_str()}\"}}"

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

# Two-byte version, one byte each for deal, cursor and choice. Each
# journal entry stores the legal input and the pre-action selection.
snapshot : Model -> Str
snapshot = |m| "P2${symbol(m.seed)}${symbol(m.pos)}${symbol(m.choice)}${m.journal}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 5 or n > 329 or n % 3 != 2 {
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
play = |start, tape| {
    bytes = Str.to_utf8(tape)
    List.fold(List.map_with_index(bytes, |_v, i| char_at(bytes, i)), start, |m, key| update(m, 1, key))
}

expect update(init(5), 1, "?") == init(5) and play(init(0), "da") == init(0)
expect update(init(39), 1, "reset") == init(39) and restore("wrong") == init(0)
expect restore("P2???") == init(0) and restore("P2ABA?xx?") == init(0)
expect List.all([0, 1, 13, 31, 63], |seed| {
    mid = play(init(seed), "dxwda")
    restore(snapshot(mid)) == mid
})
expect won.phase == "rose" and restore(snapshot(won)) == won
expect play(won, "awdxxz") == won and update(won, 1, "reset") == init(0)
expect restore("${snapshot(won)}xAA") == init(0)

won = play(init(0), "xdssxwwxsaxddwxssxwwdxsaxaxddsxwxdsx")
expect won.turn == 6 and won.rose == 6 and won.teal == 0
expect play(init(0), "xx") == play(init(0), "x")
expect {
    miss = play(init(0), "xdx")
    miss.missed and miss.turn == 1 and restore(snapshot(miss)) == miss and play(miss, "wasd") == miss
}
expect {
    teal = play(init(0), "xdxxxsax")
    teal.teal == 1 and teal.rose == 0 and teal.player == "teal" and teal.turn == 2
}
expect {
    last = init(0)
    play({ ..last, turn: 35 }, "xdx").phase == "draw"
}
expect !Str.contains(view(init(0)), "AD") and Str.contains(view(play(init(0), "x")), "AD")
