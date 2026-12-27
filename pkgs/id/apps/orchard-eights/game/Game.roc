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

# Close to losing: the fox is about to go out, or the stock is gone
# and a mutual block would leave us holding at least as many cards.
danger : Model -> Bool
danger = |m|
    m.phase == "in_progress" and (List.len(m.fox) <= 2 or (blocked(m) and List.len(m.stock) == 0 and List.len(m.hand) >= List.len(m.fox)))

# First hand index that fits; mode 0 = ordinary card, 1 = wild eight.
# 999 when there is none.
first_fit : Model, U64 -> U64
first_fit = |m, mode| {
    indices = List.map_with_index(m.hand, |card, i|
        if fits(m, card) and (if mode == 1 { card / 4 == 8 } else { card / 4 != 8 }) { i } else { 999 }
    )
    candidates = List.keep_if(indices, |i| i != 999)
    if List.len(candidates) > 0 { at(candidates, 0) } else { 999 }
}

# Suit held by most of our ordinary cards: the call for a wild eight.
best_suit : Model -> U64
best_suit = |m| {
    count = |s| List.count_if(m.hand, |c| c / 4 != 8 and c % 4 == s)
    List.fold([0, 1, 2, 3], 0, |best, s| if count(s) > count(best) { s } else { best })
}

# Hint: move the cursor onto the suggested card (an ordinary match
# first, saving eights) and say why. The cursor and wild call ride in
# the snapshot header, so the suggestion survives a restore even
# though the reply text itself is transient.
hint : Model -> Model
hint = |m| {
    warn = if List.len(m.fox) <= 2 { "DANGER fox ${List.len(m.fox).to_str()}! " } else { "" }
    plain = first_fit(m, 0)
    wild = first_fit(m, 1)
    if m.phase != "in_progress" {
        { ..m, reply: "Game over (${m.phase}) - Next for a new deal, Reset to replay this one." }
    } else if plain != 999 {
        card = at(m.hand, plain)
        why = if card / 4 == m.top / 4 { "matches rank" } else { "matches suit ${suit(m.active)}" }
        save = if wild != 999 { " (save your 8)" } else { "" }
        { ..m, pos: plain, reply: "${warn}Hint: play ${face(card)} - ${why}${save}. Press x or [Play]." }
    } else if wild != 999 {
        card = at(m.hand, wild)
        call = best_suit(m)
        { ..m, pos: wild, choice: call, reply: "${warn}Hint: play ${face(card)} (wild) and call ${suit(call)} - most of your hand. Press x or [Play]." }
    } else if List.len(m.stock) > 0 {
        { ..m, reply: "${warn}Hint: nothing fits - press z or [Draw] to draw and end your turn (streak resets)." }
    } else {
        { ..m, reply: "${warn}Hint: nothing fits and the stock is empty - press z or [Draw] to pass." }
    }
}

# The fox saves wild cards and calls the suit of its next card.
# The prefix carries what the player just did, so a turn reads as one
# exchange ("You 2H +10; Fox 2D") instead of only the fox's half.
answer : Model, Str -> Model
answer = |m, prefix| {
    plain = List.keep_if(m.fox, |c| c / 4 != 8 and fits(m, c))
    wild = List.keep_if(m.fox, |c| c / 4 == 8)
    card = at(List.concat(plain, wild), 0)
    if card != 0 {
        left = remove(m.fox, card)
        active = if card / 4 == 8 { at(left, 0) % 4 } else { card % 4 }
        phase = if List.len(left) == 0 { "lost" } else { "in_progress" }
        reply =
            if phase == "lost" { "${prefix}; Fox ${face(card)} - fox basket empty, you lose! [Next] new deal, [Reset] replay." }
            else { "${prefix}; Fox ${face(card)}" }
        { ..m, fox: left, top: card, active: active, reply: reply, phase: phase }
    } else if List.len(m.stock) > 0 {
        fox = List.append(m.fox, at(m.stock, 0))
        {
            ..m, fox: fox, stock: List.drop_first(m.stock, 1),
            reply: "${prefix}; Fox drew (fox ${List.len(fox).to_str()})",
        }
    } else {
        n = List.len(m.hand)
        f = List.len(m.fox)
        phase =
            if !blocked(m) { "in_progress" }
            else if n < f { "won" }
            else if n > f { "lost" }
            else { "draw" }
        reply =
            if phase == "in_progress" { "${prefix}; Fox passed - your move" }
            else { "${prefix}; Fox passed - ${phase} on card count (you ${n.to_str()}, fox ${f.to_str()})! [Next] new deal, [Reset] replay." }
        { ..m, phase: phase, reply: reply }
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
            { ..played, phase: "won", reply: "You ${face(card)} +${gained.to_str()} - basket empty, you win! [Next] new deal, [Reset] replay." }
        } else { answer(played, "You ${face(card)} +${gained.to_str()}") }
    } else if key == "z" and blocked(m) {
        if List.len(m.stock) > 0 {
            drawn_card = at(m.stock, 0)
            drawn = List.append(m.hand, drawn_card)
            answer({ ..next, hand: drawn, pos: List.len(m.hand), stock: List.drop_first(m.stock, 1), streak: 0 }, "You drew ${face(drawn_card)} (streak reset)")
        } else { answer({ ..next, streak: 0 }, "You passed (streak reset)") }
    } else if key == "x" {
        # Invalid plays explain themselves; no turn, journal or points
        # are spent, so a typo never costs the game.
        { ..m, reply: "Can't play ${face(card)}: need rank ${char_at(Str.to_utf8("-A23456789TJQKA"), m.top / 4)} or suit ${suit(m.active)}, or an 8. * marks playable; h for hint." }
    } else if key == "z" {
        { ..m, reply: "No draw: a * card fits - play it instead (h for hint)." }
    } else { m }
}

lower : Str -> Str
lower = |raw| match Str.from_utf8(List.map(Str.to_utf8(raw), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) {
    Ok(s) => s
    Err(_) => raw
}

help_text : Str
help_text = "Help: a/d or [<] [>] move, x/[Play] play * card, w/[Suit] call suit for an 8, z/[Draw] draw if blocked, h/[Hint] hint, n/[Next] next deal, r/[Reset] replay deal. Goal: empty your hand before the fox."

# One dispatch for keys, text-box/terminal commands and the declared
# button labels ([<] [>] [Suit] [Play] [Draw] [Hint] [Next] [Reset]
# [Help] arrive as their label text), so every surface plays the same.
# Next always deals seed+1 (the teaching deal gives way to shuffled
# packs), Reset replays the same deal; both work after win/lose/draw
# so a finished game is never a dead end. Help, hints and invalid
# input only change the reply (and hint the cursor), never the
# journal, so the E2 snapshot format is unchanged.
update : Model, U64, Str -> Model
update = |m, _pid, key| {
    n = List.len(m.hand)
    playing = m.phase == "in_progress" and n > 0
    if Str.starts_with(key, "{") { button(m, key) }
    else {
        parts = List.keep_if(Str.split_on(lower(Str.trim(key)), " "), |part| part != "")
        match parts {
            [] => m
            ["a"] | ["left"] | ["<"] => if playing { { ..m, pos: (m.pos + n - 1) % n } } else { m }
            ["d"] | ["right"] | [">"] => if playing { { ..m, pos: (m.pos + 1) % n } } else { m }
            ["w"] | ["suit"] | ["call"] => if playing { { ..m, choice: (m.choice + 1) % 4 } } else { m }
            ["x"] | ["play"] => if playing { commit(m, "x") } else { m }
            ["z"] | ["draw"] | ["pass"] => if playing { commit(m, "z") } else { m }
            ["h"] | ["hint"] => hint(m)
            ["n"] | ["next"] | ["new"] | ["continue"] => init(m.seed + 1)
            ["r"] | ["reset"] | ["restart"] | ["replay"] => init(m.seed)
            ["?"] | ["help"] | ["commands"] => { ..m, reply: help_text }
            _ => { ..m, reply: "Unknown command - type help for controls." }
        }
    }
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
                # Declared row: [<] [>] [Suit] [Play] [Draw] [Hint]
                # [Next] [Reset] [Help], by character column.
                key = if x < 4 { "a" }
                    else if x < 8 { "d" }
                    else if x < 15 { "w" }
                    else if x < 22 { "x" }
                    else if x < 29 { "z" }
                    else if x < 36 { "hint" }
                    else if x < 43 { "next" }
                    else if x < 51 { "reset" }
                    else if x < 57 { "help" }
                    else { "" }
                if key == "" { m } else { update(m, 1, key) }
            } else { m }
        }
        Err(_) => m
    }
}

score : Model -> U64
score = |m| m.points + (if m.phase == "won" { 100 + 10 * List.len(m.fox) + List.len(m.stock) } else { 0 })

# Fixed ten lines so the button row is always row 9 for pointer play:
# title, goal, table, three rack rows, reply, status, controls, buttons.
view : Model -> Str
view = |m| {
    title = "ORCHARD EIGHTS  Deal ${m.seed.to_str()}  Turn ${m.turn.to_str()}  ${score(m).to_str()} pts"
    goal = "Goal: empty your hand before the fox empties theirs."
    table = "Top ${face(m.top)}  Suit ${suit(m.active)}  Wild call ${suit(m.choice)}  Fox ${List.len(m.fox).to_str()}  Stock ${List.len(m.stock).to_str()}  Streak ${m.streak.to_str()}"
    cards = "${rack(m, 0)}\n${rack(m, 1)}\n${rack(m, 2)}"
    status =
        if m.phase == "won" { "WON ${score(m).to_str()} pts - [Next] deal ${((m.seed + 1) % 64).to_str()} or [Reset] replay" }
        else if m.phase == "lost" { "LOST ${score(m).to_str()} pts - [Next] deal ${((m.seed + 1) % 64).to_str()} or [Reset] replay" }
        else if m.phase == "draw" { "DRAW ${score(m).to_str()} pts - [Next] deal ${((m.seed + 1) % 64).to_str()} or [Reset] replay" }
        else if danger(m) and List.len(m.fox) <= 2 { "DANGER: fox has ${List.len(m.fox).to_str()} card(s) and can go out soon - play your * cards fast!" }
        else if danger(m) { "DANGER: stock empty and you hold ${List.len(m.hand).to_str()} vs fox ${List.len(m.fox).to_str()} - a mutual block loses." }
        else if blocked(m) { if List.len(m.stock) == 0 { "Blocked, stock empty: z/[Draw] passes (fewer cards wins a mutual block)." } else { "Blocked: no * card fits - z/[Draw] draws one and ends your turn." } }
        else { "Play a * card matching rank or suit ${suit(m.active)}; 8 is wild (w/[Suit] calls its suit)." }
    "${title}\n${goal}\n${table}\n${cards}\n${m.reply}\n${status}\na/d move  w wild suit  x play  z draw  h hint  n next  r reset  ? help  (* playable, > selected)\n[<] [>] [Suit] [Play] [Draw] [Hint] [Next] [Reset] [Help]"
}

records : Model -> Str
records = |m|
    "{\"seed\":${m.seed.to_str()},\"turn\":${m.turn.to_str()},\"hand\":${List.len(m.hand).to_str()},\"rival\":${List.len(m.fox).to_str()},\"score\":${score(m).to_str()},\"app_result\":{\"app_id\":\"orchard-eights\",\"result_kind\":\"match\",\"players\":[\"grower\",\"fox\"],\"score\":${score(m).to_str()},\"outcome\":\"${m.phase}\",\"summary\":\"Orchard Eights ${m.phase} in ${m.turn.to_str()} turns\"}}"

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

# "?" is help now (reply only, no turn spent); cursor moves are free.
expect Str.contains(update(init(5), 1, "?").reply, "Help:") and update(init(5), 1, "?").turn == 0 and play(init(0), "da") == init(0)
expect update(init(39), 1, "reset") == init(39) and restore("wrong") == init(0)
expect restore("E2???") == init(0) and restore("E2ABA?xx?") == init(0)
# Snapshot roundtrip: gameplay state, cursor and wild call restore
# exactly. The reply is transient feedback (here an invalid play at
# some seeds) and is not journalled, so it alone may differ.
expect List.all([0, 1, 13, 31, 63], |seed| {
    mid = play(init(seed), "dxwda")
    back = restore(snapshot(mid))
    snapshot(back) == snapshot(mid) and back.hand == mid.hand and back.fox == mid.fox and back.top == mid.top and back.turn == mid.turn and back.points == mid.points and back.pos == mid.pos and back.choice == mid.choice
})
# Legacy E2 snapshots from before the reply/feedback changes restore.
expect restore("E2AAAxAA") == play(init(0), "x") and restore("E2AAAxAAxAAxAAxAAxAA").phase == "won"
expect won.phase == "won" and restore(snapshot(won)) == won
expect play(won, "awdxxz") == won and update(won, 1, "reset") == init(0)
expect restore("${snapshot(won)}xAA") == init(0)

won = play(init(0), "xxxxx")
expect won.turn == 5 and score(won) == 203 and List.len(won.fox) == 1 and won.hand == []
# A win is not a dead end: Next deals the next (shuffled) pack,
# Reset replays the teaching deal.
expect update(won, 1, "next") == init(1) and update(won, 1, "n") == init(1) and Str.contains(view(won), "WON")
# Lose to completion on the teaching deal: waste the wild early and
# the fox goes out on turn five. Next/Reset continue from there too.
lost = play(init(0), "xxxaxz")
expect lost.phase == "lost" and lost.turn == 5 and lost.fox == [] and restore(snapshot(lost)) == lost
expect update(lost, 1, "next") == init(1) and update(lost, 1, "reset") == init(0) and play(lost, "x") == lost and Str.contains(view(lost), "LOST")
# Invalid input explains itself and spends no turn/journal/points.
expect Str.contains(play(init(0), "z").reply, "No draw") and play(init(0), "z").turn == 0 and play(init(0), "z").journal == ""
expect Str.contains(play(init(0), "dx").reply, "Can't play 3D") and play(init(0), "dx").hand == play(init(0), "d").hand and play(init(0), "dx").turn == 0
expect Str.contains(update(init(0), 1, "bogus").reply, "Unknown command") and update(init(0), 1, "bogus").turn == 0
expect play(init(0), "x").top == 9
expect {
    m = init(0)
    stuck = { ..m, hand: [13], fox: [18], stock: [] }
    drawn = update(stuck, 1, "z")
    drawn.phase == "draw" and update(drawn, 1, "next") == init(1) and Str.contains(view(drawn), "DRAW")
}
expect {
    m = init(0)
    after = play({ ..m, hand: [33, 8], fox: [18, 19] }, "wx")
    after.active == 1 and after.top == 33 and List.len(after.fox) == 3
}

# Goal, danger and the declared button row are always in view; the
# fox at two cards (after xxx on the teaching deal) raises DANGER.
expect Str.contains(view(init(0)), "Goal: empty your hand") and Str.contains(view(init(0)), "[<] [>] [Suit] [Play] [Draw] [Hint] [Next] [Reset] [Help]")
expect !Str.contains(view(init(0)), "DANGER") and Str.contains(view(play(init(0), "xxx")), "DANGER: fox has 2")
# Text commands and button labels are the same actions as the keys,
# case-insensitively, for the text box / terminal.
expect update(init(0), 1, "Play") == play(init(0), "x") and update(init(0), 1, "DRAW") == play(init(0), "z")
expect update(init(0), 1, ">").pos == 1 and update(init(0), 1, "<").pos == 4 and update(init(0), 1, "Suit").choice == 1
expect update(init(0), 1, "Next") == init(1) and update(play(init(0), "x"), 1, "Reset") == init(0)
expect Str.contains(update(init(0), 1, "Help").reply, "h/[Hint]") and update(init(0), 1, "hint") == update(init(0), 1, "h")
# Hint moves the cursor to a playable ordinary card, calls the best
# suit for a lone wild, and says draw when blocked. Its cursor rides
# the snapshot header, so the suggestion survives a restore.
expect Str.contains(update(init(0), 1, "hint").reply, "Hint: play 2H") and update(init(0), 1, "hint").pos == 0
expect {
    m = { ..init(0), hand: [33, 13] }
    hinted = update(m, 1, "hint")
    hinted.pos == 0 and hinted.choice == 1 and Str.contains(hinted.reply, "call D")
}
expect {
    m = { ..init(0), hand: [13, 8] }
    hinted = update(m, 1, "hint")
    hinted.pos == 1 and restore(snapshot(hinted)).pos == 1
}
expect Str.contains(update({ ..init(0), hand: [13], stock: [] }, 1, "hint").reply, "nothing fits")

# Buttons: tapping a card selects it, the bottom row plays/draws/
# hints/nexts/resets/helps exactly like the keys; other clicks do
# nothing.
click_at : Str, Str -> Str
click_at = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
expect update(init(0), 1, click_at("7", "3")).pos == 2
expect update(init(0), 1, click_at("20", "9")) == play(init(0), "x")
expect update(init(0), 1, click_at("32", "9")) == update(init(0), 1, "hint")
expect update(won, 1, click_at("37", "9")) == init(1)
expect update(play(init(0), "x"), 1, click_at("45", "9")) == init(0)
expect Str.contains(update(init(0), 1, click_at("53", "9")).reply, "Help:")
expect update(init(0), 1, click_at("7", "0")) == init(0)
expect Str.contains(view(init(0)), "[Play]") and Str.contains(view(init(0)), "pts")
# Live points: a play scores at once, a wild scores extra, streak
# pays, and the reply shows the exchange with its points.
expect play(init(0), "x").points == 10 and play(init(0), "xxxx").points == 50
expect Str.contains(play(init(0), "x").reply, "You 2H +10; Fox 2D")
