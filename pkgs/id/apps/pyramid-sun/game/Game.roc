# Pyramid Sun. Remove open pairs worth thirteen before dusk.
Model : {
    seed : U64, pos : U64, choice : U64, journal : Str,
    cards : List(U64), reserve : List(U64), turn : U64,
    cleared : U64, phase : Str,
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

# Shuffle the five complementary pairs as units. Two complete pairs
# form the base. The split pair spans row three and the sun wheel.
init : U64 -> Model
init = |seed| {
    deal = seed % 64
    order = shuffle([0, 1, 2, 3, 4], deal)
    left = List.map(order, |i| at([28, 8, 22, 48, 17], i))
    right = List.map(order, |i| at([25, 46, 35, 6, 39], i))
    second = shuffle([at(left, 3), at(right, 3)], deal * 11)
    third = shuffle([at(left, 4), at(left, 2), at(right, 2)], deal * 13)
    base = shuffle([at(left, 0), at(right, 0), at(left, 1), at(right, 1)], deal * 19)
    cards = List.concat(List.concat(List.concat([55], second), third), base)
    reserve = shuffle([at(right, 4), 16, 26, 23], deal * 17)
    {
        seed: deal, pos: 6, choice: 10, journal: "",
        cards: cards, reserve: reserve, turn: 0, cleared: 0, phase: "in_progress",
    }
}

free : Model, U64 -> Bool
free = |m, i| {
    offset = if i == 0 { 1 } else if i < 3 { 2 } else { 3 }
    at(m.cards, i) != 0 and (i >= 6 or (at(m.cards, i + offset) == 0 and at(m.cards, i + offset + 1) == 0))
}

position : Model, U64, U64 -> Model
position = |m, pos, choice| {
    valid = choice == 10 or (choice < 10 and free(m, choice) and at(m.cards, choice) / 4 != 13)
    if m.phase == "in_progress" and pos < 10 and valid { { ..m, pos: pos, choice: choice } } else { m }
}

# Only removal or a wheel turn consumes daylight. Clear the old
# selection on either, so a save never points at a removed card.
pay : Model, Str, List(U64), List(U64), U64 -> Model
pay = |m, key, cards, reserve, count| {
    turn = m.turn + 1
    cleared = m.cleared + count
    phase = if cleared == 10 { "cleared" } else if turn == 12 { "dusk" } else { "in_progress" }
    {
        ..m, cards: cards, reserve: reserve, cleared: cleared, turn: turn, choice: 10, phase: phase,
        journal: "${m.journal}${key}${symbol(m.pos)}${symbol(m.choice)}",
    }
}

act : Model, Str -> Model
act = |m, key| {
    rank = at(m.cards, m.pos) / 4
    sun = at(m.reserve, 0)
    if key == "w" {
        next = if sun == 0 { m.reserve } else { List.append(List.drop_first(m.reserve, 1), sun) }
        pay(m, key, m.cards, next, 0)
    } else if !free(m, m.pos) {
        m
    } else if key == "z" and sun != 0 and rank + sun / 4 == 13 {
        pay(m, key, put(m.cards, m.pos, 0), List.drop_first(m.reserve, 1), 1)
    } else if key != "x" {
        m
    } else if rank == 13 {
        pay(m, key, put(m.cards, m.pos, 0), m.reserve, 1)
    } else if m.choice == m.pos {
        { ..m, choice: 10 }
    } else if m.choice == 10 {
        { ..m, choice: m.pos }
    } else if rank + at(m.cards, m.choice) / 4 == 13 {
        pay(m, key, put(put(m.cards, m.pos, 0), m.choice, 0), m.reserve, 2)
    } else {
        m
    }
}

# Word/button aliases canonicalise to the tape keys, so the journal
# and snapshot replay are unchanged.
canonical : Str -> Str
canonical = |key|
    if key == "left" or key == "<" { "a" }
    else if key == "right" or key == ">" { "d" }
    else if key == "pin" or key == "pair" or key == "king" or key == "enter" or key == "space" { "x" }
    else if key == "sun" { "z" }
    else if key == "rotate" or key == "wheel" { "w" }
    else if key == "hint" { "h" }
    else { key }

# Hint moves the cursor to a free king, else a free card that pairs
# with the sun, else a free card that pairs with another free card.
hint_target : Model -> U64
hint_target = |m| {
    cells = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]
    rank = |i| at(m.cards, i) / 4
    kings = List.keep_if(cells, |i| free(m, i) and rank(i) == 13)
    sun = List.keep_if(cells, |i| free(m, i) and rank(i) + at(m.reserve, 0) / 4 == 13)
    pairs = List.keep_if(cells, |i| free(m, i) and List.any(cells, |j| j != i and free(m, j) and rank(i) + rank(j) == 13))
    List.first(List.concat(List.concat(kings, sun), pairs)) ?? m.pos
}

# Undo replays the journal without its last entry.
undo_step : Model -> Model
undo_step = |m| {
    bytes = Str.to_utf8(m.journal)
    kept = List.drop_last(bytes, 3)
    steps = List.map_with_index(kept, |_b, i| i)
    List.fold(steps, init(m.seed), |state, i|
        if i % 3 == 0 {
            prior = position(state, number(kept, i + 1), number(kept, i + 2))
            update(prior, 1, char_at(kept, i))
        } else {
            state
        }
    )
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = canonical(raw)
    if key == "reset" { init(m.seed) }
    else if key == "undo" { if m.journal == "" { m } else { undo_step(m) } }
    else if key == "h" and m.phase == "in_progress" { { ..m, pos: hint_target(m) } }
    else if key == "next" and m.phase != "in_progress" { init(m.seed + 1) }
    else if m.phase != "in_progress" { m }
    else if key == "a" { { ..m, pos: (m.pos + 9) % 10 } }
    else if key == "d" { { ..m, pos: (m.pos + 1) % 10 } }
    else { act(m, key) }
}

score : Model -> U64
score = |m| 10 * m.cleared + (if m.phase == "cleared" { 5 * (12 - m.turn) } else { 0 })

row : Model, List(U64) -> Str
row = |m, indices|
    List.fold(indices, "", |s, i| {
        mark =
            if i == m.pos and i == m.choice { "!" }
            else if i == m.pos { ">" }
            else if i == m.choice { "+" }
            else { " " }
        "${s}${mark}${face(at(m.cards, i))}  "
    })

view : Model -> Str
view = |m| {
    title = "PYRAMID SUN   Daylight ${m.turn.to_str()}/12   Cleared ${m.cleared.to_str()}/10   Score ${score(m).to_str()}"
    wheel = List.fold(m.reserve, "Sun", |s, c| "${s} ${face(c)}")
    top = "        ${row(m, [0])}\n     ${row(m, [1, 2])}"
    base = "   ${row(m, [3, 4, 5])}\n${row(m, [6, 7, 8, 9])}"
    rank = at(m.cards, m.pos) / 4
    status =
        if m.phase != "in_progress" { "${m.phase} +${score(m).to_str()}  next for a new deal, reset to retry" }
        else if m.turn == 11 { "DANGER last daylight: pair or clear the king now" }
        else if rank == 0 { "Empty" }
        else if !free(m, m.pos) { "Covered below" }
        else if rank == 13 { "x clear king" }
        else if m.pos == m.choice { "x unpin" }
        else if rank + at(m.reserve, 0) / 4 == 13 { "z use sun" }
        else if m.choice == 10 { "x pin" }
        else if rank + at(m.cards, m.choice) / 4 == 13 { "x pair" }
        else { "Need sum 13" }
    pin = face(at(m.cards, m.choice))
    "${title}\n${wheel}\n${top}\n${base}\nPin ${pin}   ${status}\nControls: a/d move  x pin/pair/K  z use sun  w rotate  h hint  undo  reset\n[< left] [> right] [Pin x] [Sun z] [Rotate w] [Hint hint] [Undo undo] [Next next] [Reset reset]\nLegend: > cursor  + pin  ! both  A=1 J=11 Q=12 K=13  -- empty"
}

records : Model -> Str
records = |m|
    "{\"turn\":${m.turn.to_str()},\"cleared\":${m.cleared.to_str()},\"score\":${score(m).to_str()},\"app_result\":{\"app_id\":\"pyramid-sun\",\"result_kind\":\"completion\",\"players\":[\"keeper\"],\"score\":${score(m).to_str()},\"outcome\":\"${m.phase}\",\"summary\":\"Pyramid Sun ${m.cleared.to_str()} of 10 cleared\"}}"

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

# Two-byte version, one byte each for deal, cursor and choice. Each
# journal entry stores the legal input and the pre-action selection.
snapshot : Model -> Str
snapshot = |m| "S2${symbol(m.seed)}${symbol(m.pos)}${symbol(m.choice)}${m.journal}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 5 or n > 41 or n % 3 != 2 {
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
expect restore("S2???") == init(0) and restore("S2ABA?xx?") == init(0)
expect List.all([0, 1, 13, 31, 63], |seed| {
    mid = play(init(seed), "dxwda")
    restore(snapshot(mid)) == mid
})
expect won.phase == "cleared" and restore(snapshot(won)) == won
expect play(won, "awdxxz") == won and update(won, 1, "reset") == init(0)
expect restore("${snapshot(won)}xAA") == init(0)

won = play(init(0), "xdxdxdxaaaaxaxazaxaxax")
expect won.turn == 6 and won.cleared == 10 and score(won) == 130
expect play(init(0), "xx") == init(0)
expect play(init(0), "ax") == play(init(0), "a")
expect play(init(0), "xddx").choice == 6 and play(init(0), "xddx").turn == 0
expect {
    m = play(init(0), "xdx")
    free(m, 3) and !free(m, 4) and score(m) == 20
}
expect {
    dark = play(init(0), "wwwwwwwwwwww")
    dark.phase == "dusk" and score(dark) == 0 and restore(snapshot(dark)) == dark
}
expect {
    pin = play(init(0), "xdxdx")
    restore(snapshot(pin)) == pin and pin.choice == 8
}

# Oracle: controls legend names every accepted command and glyph without ANSI escapes.
expect {
    v = view(init(0))
    Str.contains(v, "Controls: a/d move  x pin/pair/K  z use sun  w rotate  h hint  undo  reset")
    and Str.contains(v, "Legend: > cursor  + pin  ! both  A=1 J=11 Q=12 K=13  -- empty")
    and !Str.contains(v, "\u(001b)")
}

# Oracle: invalid commands are safe no-ops and reset matches init across seeds.
expect List.all([0, 7, 39, 63], |seed| {
    fresh = init(seed)
    mid = play(fresh, "dxwd")
    update(fresh, 1, "?") == fresh
    and update(fresh, 1, "bad") == fresh
    and update(fresh, 1, "") == fresh
    and update(fresh, 1, "p") == fresh
    and update(mid, 1, "reset") == fresh
})

# Lane SL: aliases, next deal, buttons and live score.
expect update(init(0), 1, "left") == update(init(0), 1, "a")
    and update(init(0), 1, "right") == update(init(0), 1, "d")
    and update(play(init(0), "xdx"), 1, "rotate") == update(play(init(0), "xdx"), 1, "w")
    and update(won, 1, "next") == init(1)
    and update(init(0), 1, "next") == init(0)
    and Str.contains(view(init(0)), "[Pin x]")
    and Str.contains(view(init(0)), "Score 0")
    and Str.contains(view(play(init(0), "wwwwwwwwwww")), "DANGER last daylight")

# Lane SM: hint finds a playable card; undo replays without the
# last journal entry, including after dusk.
expect {
    m = init(0)
    hinted = update(m, 1, "hint")
    free(hinted, hinted.pos) and Str.contains(view(m), "[Hint hint]")
    and update(m, 1, "undo") == m
    and update(play(m, "xdx"), 1, "undo").cleared == 0
    and update(play(m, "wwwwwwwwwwww"), 1, "undo").phase == "in_progress"
    and restore(snapshot(update(play(m, "xdxw"), 1, "undo"))) == update(play(m, "xdxw"), 1, "undo")
}
