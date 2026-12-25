# Crest Tricks. Jacks to aces, four suits. Hearts are trump.
import kit.Tape

Model : {
    seed : U64, pos : U64, choice : U64, journal : Str,
    hand : List(U64), rival : List(U64), lead : U64, turn : U64,
    score : U64, mine : U64, theirs : U64, result : Str, phase : Str,
    points : U64, streak : U64,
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
rack : List(U64), U64, U64 -> Str
rack = |cards, pos, row| {
    labels = List.map_with_index(cards, |card, i|
        if i / 8 != row { "" }
        else if i == pos { ">${face(card)}" }
        else { " ${face(card)}" }
    )
    List.fold(labels, "", |acc, label| "${acc}${label}")
}

remove : List(U64), U64 -> List(U64)
remove = |cards, card| List.keep_if(cards, |c| c != card)


init : U64 -> Model
init = |seed| {
    deal = seed % 64
    cards = shuffle([56, 54, 51, 57, 48, 53, 59, 46, 52, 58, 47, 49, 44, 45, 55, 50], deal)
    {
        seed: deal, pos: 0, choice: 0, journal: "",
        hand: List.map([0, 1, 2, 3, 4, 5, 6, 7], |i| at(cards, i)),
        rival: List.drop_first(cards, 8), lead: 0, turn: 0,
        score: 0, mine: 0, theirs: 0, result: "First trick", phase: "in_progress", points: 0, streak: 0,
    }
}

position : Model, U64, U64 -> Model
position = |m, pos, choice|
    if m.phase == "in_progress" and pos < List.len(m.hand) and choice == 0 {
        { ..m, pos: pos }
    } else { m }

legal : List(U64), U64, U64 -> Bool
legal = |cards, lead, card|
    lead == 0 or card % 4 == lead % 4 or !List.any(cards, |c| c % 4 == lead % 4)

# Only a trump or a higher card of the same suit can beat the lead.
beats : U64, U64 -> Bool
beats = |reply, lead|
    if reply % 4 == lead % 4 { reply > lead } else { reply % 4 == 0 }

cost : U64 -> U64
cost = |card| card + (if card % 4 == 0 { 100 } else { 0 })

cheapest : List(U64) -> U64
cheapest = |cards|
    List.fold(cards, at(cards, 0), |best, card|
        if cost(card) < cost(best) { card } else { best })

answer : List(U64), U64 -> U64
answer = |cards, lead| {
    options = List.keep_if(cards, |c| legal(cards, lead, c))
    wins = List.keep_if(options, |c| beats(c, lead))
    if List.len(wins) > 0 { cheapest(wins) } else { cheapest(options) }
}

cpu_lead : List(U64) -> U64
cpu_lead = |cards| {
    plain = List.keep_if(cards, |c| c % 4 != 0)
    if List.len(plain) > 0 {
        List.fold(plain, at(plain, 0), |best, card| if card > best { card } else { best })
    } else {
        cheapest(cards)
    }
}

trick : Model -> Model
trick = |m| {
    mine = at(m.hand, m.pos)
    if !legal(m.hand, m.lead, mine) {
        m
    } else {
        theirs = if m.lead == 0 { answer(m.rival, mine) } else { m.lead }
        took = if m.lead == 0 { !beats(theirs, mine) } else { beats(mine, theirs) }
        turn = m.turn + 1
        score = if took { m.score + 1 } else { m.score }
        streak = if took { m.streak + 1 } else { 0 }
        points = if took { m.points + 10 + 5 * m.streak } else { m.points }
        hand = remove(m.hand, mine)
        rival = remove(m.rival, theirs)
        phase = if turn < 8 { "in_progress" } else if score > 4 { "won" } else if score == 4 { "draw" } else { "lost" }
        {
            ..m, turn: turn, score: score, hand: hand, rival: rival,
            pos: if m.pos < List.len(hand) { m.pos } else { 0 },
            lead: if took or List.len(rival) == 0 { 0 } else { cpu_lead(rival) },
            mine: mine, theirs: theirs, points: points, streak: streak,
            result: if took { "Your trick: ${face(mine)} takes ${face(theirs)}" }
                else { "CPU trick: ${face(theirs)} takes ${face(mine)}" },
            phase: phase, journal: "${m.journal}x${symbol(m.pos)}A",
        }
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, key| {
    n = List.len(m.hand)
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if key == "a" { { ..m, pos: (m.pos + n - 1) % n } }
    else if key == "d" { { ..m, pos: (m.pos + 1) % n } }
    else if key == "x" { trick(m) }
    else { m }
}

view : Model -> Str
view = |m| {
    rival = m.turn - m.score
    title = "CREST TRICKS   You ${m.score.to_str()}  CPU ${rival.to_str()}   ${m.points.to_str()} pts  streak x${m.streak.to_str()}"
    previous = "Last  You ${face(m.mine)}  CPU ${face(m.theirs)}"
    table = "Lead ${face(m.lead)}  Trump H"
    hint =
        if m.phase != "in_progress" { "${m.phase}  reset" }
        else if m.lead == 0 { "Your lead" }
        else if legal(m.hand, m.lead, at(m.hand, m.pos)) { "x reply" }
        else { "Must follow ${suit(m.lead)} - ${face(at(m.hand, m.pos))} is illegal" }
    "${title}\n${previous}\n${table}\n${rack(m.hand, m.pos, 0)}\n${m.result}   ${hint}\nA K Q J high to low. H trumps.\na/d choose  x play  follow suit"
}

records : Model -> Str
records = |m| {
    rival = m.turn - m.score
    "{\"turn\":${m.turn.to_str()},\"score\":${m.points.to_str()},\"tricks\":${m.score.to_str()},\"rival\":${rival.to_str()},\"app_result\":{\"app_id\":\"crest-tricks\",\"result_kind\":\"match\",\"players\":[\"herald\",\"cpu\"],\"score\":${m.points.to_str()},\"outcome\":\"${m.phase}\",\"summary\":\"Crest Tricks ${m.score.to_str()} to ${rival.to_str()}\"}}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

# Two-byte version, one byte each for deal, cursor and choice. Each
# journal entry stores the legal input and the pre-action selection.
snapshot : Model -> Str
snapshot = |m| "C2${symbol(m.seed)}${symbol(m.pos)}${symbol(m.choice)}${m.journal}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 5 or n > 29 or n % 3 != 2 {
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
expect restore("C2???") == init(0) and restore("C2ABA?xx?") == init(0)
expect List.all([0, 1, 13, 31, 63], |seed| {
    mid = play(init(seed), "dxwda")
    restore(snapshot(mid)) == mid
})
expect won.phase == "won" and restore(snapshot(won)) == won
expect play(won, "awdxxz") == won and update(won, 1, "reset") == init(0)
expect restore("${snapshot(won)}xAA") == init(0)

won = play(init(0), "xddxxddxdddxxxx")
expect won.turn == 8 and won.score == 6 and won.rival == [] and won.hand == []
expect won.points == 95 and won.phase == "won"
expect answer([59, 47, 55], 54) == 47 and cpu_lead([52, 47, 55]) == 55
expect beats(44, 59) and !beats(59, 44) and !beats(59, 46)
expect answer([44, 47], 59) == 47
expect {
    following = play(init(0), "xx")
    illegal = update(following, 1, "d")
    following.lead == 55 and following.score == 1 and update(illegal, 1, "x") == illegal
}
expect List.len(Str.to_utf8(snapshot(won))) == 29
