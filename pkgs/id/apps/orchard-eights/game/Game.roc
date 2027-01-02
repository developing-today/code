# Wild eights among the orchard rows. Card = rank * 4 + suit.
import kit.Tape
import lib.RocJson
import primitives.Cohort

Model : {
    difficulty : Str,
    seed : U64, pos : U64, choice : U64, journal : Str,
    hand : List(U64), fox : List(U64), stock : List(U64),
    top : U64, active : U64, turn : U64, phase : Str, reply : Str, points : U64, streak : U64,
    level : U64, debt : U64, hints : U64, retries : U64,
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


# Level 0 is the classic 5-vs-5 deal. Each level above it deals the
# player one extra card to shed (fox still five, stock shrinks), so a
# win escalates for real; a loss eases back down on reset. Debt (hint
# charges), hints used this deal and retries ride along in the model
# and the snapshot suffix, so reset/next/restore cannot shed them.
deal : U64, U64, U64, U64, U64 -> Model
deal = |seed, level, debt, hints, retries| {
    capped = if level > 5 { 5 } else { level }
    deal_seed = seed % 64
    cards = shuffle([
        8, 13, 18, 23, 33, 9, 14, 19, 21, 35, 4,
        5, 6, 7, 10, 11, 12, 15, 16, 17, 20, 22, 32, 34,
    ], deal_seed)
    mine = 5 + capped
    top = at(cards, mine + 5)
    {
        difficulty: "normal",
        seed: deal_seed, pos: 0, choice: 0, journal: "",
        hand: List.take_first(cards, mine),
        fox: List.take_first(List.drop_first(cards, mine), 5),
        stock: List.drop_first(cards, mine + 6), top: top, active: top % 4,
        turn: 0, phase: "in_progress", reply: "You open", points: 0, streak: 0,
        level: capped,
        debt: if debt > 150 { 150 } else { debt },
        hints: if hints > 3 { 3 } else { hints },
        retries: if retries > 63 { 63 } else { retries },
    }
}

init : U64 -> Model
init = |seed| deal(seed, 0, 0, 0, 0)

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
# first, saving eights) and say why. At most three hints per deal,
# charged escalating debt (5, then 15, then 30) that survives reset,
# next, loss and restore and is deducted from the score, so the
# solver is never free. The cursor and wild call ride in the snapshot
# header and the debt in its suffix, so both survive a restore even
# though the reply text itself is transient.
hint : Model -> Model
hint = |m| {
    warn = if List.len(m.fox) <= 2 { "DANGER fox ${List.len(m.fox).to_str()}! " } else { "" }
    cost = if m.hints == 0 { 5 } else if m.hints == 1 { 15 } else { 30 }
    debt = if m.debt + cost > 150 { 150 } else { m.debt + cost }
    charged = { ..m, hints: m.hints + 1, debt: debt }
    note = " (hint ${(m.hints + 1).to_str()} of 3, debt +${cost.to_str()} = ${debt.to_str()})"
    plain = first_fit(m, 0)
    wild = first_fit(m, 1)
    if plain != 999 {
        card = at(m.hand, plain)
        why = if card / 4 == m.top / 4 { "matches rank" } else { "matches suit ${suit(m.active)}" }
        save = if wild != 999 { " (save your 8)" } else { "" }
        { ..charged, pos: plain, reply: "${warn}Hint: play ${face(card)} - ${why}${save}. Press x or play.${note}" }
    } else if wild != 999 {
        card = at(m.hand, wild)
        call = best_suit(m)
        { ..charged, pos: wild, choice: call, reply: "${warn}Hint: play ${face(card)} (wild) and call ${suit(call)} - most of your hand. Press x or play.${note}" }
    } else if List.len(m.stock) > 0 {
        { ..charged, reply: "${warn}Hint: nothing fits - press z or draw to draw and end your turn (streak resets).${note}" }
    } else {
        { ..charged, reply: "${warn}Hint: nothing fits and the stock is empty - press z or draw to pass.${note}" }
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
        moved = { ..m, fox: left, top: card, active: active, phase: phase }
        reply =
            if phase == "lost" { "${prefix}; Fox ${face(card)} - fox basket empty, you lose! Grade ${grade(moved)} - reset retries an easier level; next is not earned." }
            else { "${prefix}; Fox ${face(card)}" }
        { ..moved, reply: reply }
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
        moved = { ..m, phase: phase }
        tail =
            if phase == "won" { "next for a harder level, reset to replay" }
            else if phase == "draw" { "next at the same level, reset to replay" }
            else { "reset retries an easier level; next is not earned" }
        reply =
            if phase == "in_progress" { "${prefix}; Fox passed - your move" }
            else { "${prefix}; Fox passed - ${phase} on card count (you ${n.to_str()}, fox ${f.to_str()})! Grade ${grade(moved)} - ${tail}." }
        { ..moved, reply: reply }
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
            final = { ..played, phase: "won" }
            { ..final, reply: "You ${face(card)} +${gained.to_str()} - basket empty, you win! Grade ${grade(final)} - next for a harder level, reset to replay." }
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
        { ..m, reply: "ERROR: Can't play ${face(card)}: need rank ${char_at(Str.to_utf8("-A23456789TJQKA"), m.top / 4)} or suit ${suit(m.active)}, or an 8. * marks playable; h for hint. Nothing changed." }
    } else if key == "z" {
        { ..m, reply: "ERROR: No draw: a * card fits - play it instead (h for hint). Nothing changed." }
    } else { m }
}

lower : Str -> Str
lower = |raw| match Str.from_utf8(List.map(Str.to_utf8(raw), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) {
    Ok(s) => s
    Err(_) => raw
}

help_text : Str
help_text = "Help: the Buttons row sends its exact commands. a/d or < > move, x/play play a * card, w/suit call the suit for an 8, z/draw draw if blocked, h/hint hint (max 3 per deal; debt 5/15/30 survives reset, next and restore), r/reset retry this deal (retry +1 and debt survive; after a loss the level eases), ?/help help. next is earned only by a win (level up: you hold one more card) or a draw (same level). Goal: empty your hand before the fox. Final grade S-F from score after debt and retry penalties."

# One dispatch for keys, text-box/terminal commands and the verbatim
# Buttons row labels (the deck sends each label exactly as shown, and
# every label is a command this parser accepts as-is), so every
# surface plays the same. next is earned only by a win (level up) or
# a draw (same level) - never a seed-shopping skip; reset retries the
# same deal at the same level (one easier after a loss) but retries
# and hint debt survive it, so neither farming nor debt-shedding
# pays. Junk, extra arguments and commands that are not live in the
# current state are a loud ERROR with zero state change.
over_error : Model -> Model
over_error = |m| {
    tail = if m.phase == "lost" { "reset to retry an easier level; next is not earned" } else { "next for a new deal, reset to replay" }
    { ..m, reply: "ERROR: game over (${m.phase}) - ${tail}. Nothing changed." }
}

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(id_diff_parts) =>
            if id_diff_parts.before == "difficulty" or id_diff_parts.before == "DIFFICULTY" or id_diff_parts.before == "Difficulty" {
                match Cohort.parse_difficulty(id_diff_parts.after) {
                    Ok(id_diff_d) => if id_diff_d == "easy" or id_diff_d == "normal" or id_diff_d == "hard" { Ok(id_diff_d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    match id_parse_diff_cmd(ev) {
        Ok(id_diff_d) => { ..m, difficulty: id_diff_d }
        Err(_) => {
            id_diff_next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and id_diff_next.difficulty == "normal" {
                { ..id_diff_next, difficulty: m.difficulty }
            } else {
                id_diff_next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, key| {
    n = List.len(m.hand)
    playing = m.phase == "in_progress" and n > 0
    if Str.starts_with(key, "{") { button(m, key) }
    else {
        parts = List.keep_if(Str.split_on(lower(Str.trim(key)), " "), |part| part != "")
        match parts {
            [] => { ..m, reply: "ERROR: empty command - type help. Nothing changed." }
            ["a"] | ["left"] | ["<"] => if playing { { ..m, pos: (m.pos + n - 1) % n } } else { over_error(m) }
            ["d"] | ["right"] | [">"] => if playing { { ..m, pos: (m.pos + 1) % n } } else { over_error(m) }
            ["w"] | ["suit"] | ["call"] =>
                if !playing { over_error(m) }
                else if List.any(m.hand, |c| c / 4 == 8) { { ..m, choice: (m.choice + 1) % 4 } }
                else { { ..m, reply: "ERROR: no 8 in hand to call a suit for. Nothing changed." } }
            ["x"] | ["play"] => if playing { commit(m, "x") } else { over_error(m) }
            ["z"] | ["draw"] | ["pass"] => if playing { commit(m, "z") } else { over_error(m) }
            ["h"] | ["hint"] =>
                if !playing { over_error(m) }
                else if m.hints >= 3 { { ..m, reply: "ERROR: hint limit reached (3 per deal, debt ${m.debt.to_str()}) - no hint charged. Nothing changed." } }
                else { hint(m) }
            ["n"] | ["next"] | ["new"] | ["continue"] =>
                if m.phase == "won" {
                    level = if m.level >= 5 { 5 } else { m.level + 1 }
                    { ..deal(m.seed + 1, level, m.debt, 0, m.retries), reply: "Level ${(level + 1).to_str()} deal ${((m.seed + 1) % 64).to_str()} - you hold ${(5 + level).to_str()} cards. Debt ${m.debt.to_str()} carries." }
                } else if m.phase == "draw" {
                    { ..deal(m.seed + 1, m.level, m.debt, 0, m.retries), reply: "Level ${(m.level + 1).to_str()} deal ${((m.seed + 1) % 64).to_str()} after the draw. Debt ${m.debt.to_str()} carries." }
                } else {
                    { ..m, reply: "ERROR: next is earned only by a win or draw - finish this deal (reset retries it; debt and retries survive). Nothing changed." }
                }
            ["r"] | ["reset"] | ["restart"] | ["replay"] => {
                level = if m.phase == "lost" and m.level > 0 { m.level - 1 } else { m.level }
                retries = if m.retries >= 63 { 63 } else { m.retries + 1 }
                { ..deal(m.seed, level, m.debt, 0, retries), reply: "Retry ${retries.to_str()} of deal ${m.seed.to_str()} at level ${(level + 1).to_str()} - debt ${m.debt.to_str()} survives." }
            }
            ["?"] | ["help"] | ["commands"] => { ..m, reply: help_text }
            [one] => { ..m, reply: "ERROR: unknown command '${one}' - type help. Nothing changed." }
            _ => { ..m, reply: "ERROR: extra arguments - one command only, type help. Nothing changed." }
        }
    }
}

# The live Buttons row: only commands that do something right now,
# each label verbatim a parser command, so button-only play can move,
# call a suit, play, draw, hint, advance after a win/draw, retry
# after a loss, and always reset or ask for help.
buttons : Model -> List(Str)
buttons = |m|
    if m.phase == "won" or m.phase == "draw" { ["next", "reset", "help"] }
    else if m.phase == "lost" { ["reset", "help"] }
    else {
        moves = if List.len(m.hand) > 1 { ["<", ">"] } else { [] }
        suit_btn = if List.any(m.hand, |c| c / 4 == 8) { ["suit"] } else { [] }
        action =
            if blocked(m) { ["draw"] }
            else if fits(m, at(m.hand, m.pos)) { ["play"] }
            else { [] }
        hint_btn = if m.hints < 3 { ["hint"] } else { [] }
        List.concat(moves, List.concat(suit_btn, List.concat(action, List.concat(hint_btn, ["reset", "help"]))))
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
                # The Buttons row starts at column 9 ("Buttons: ");
                # map the tapped column through the same live token
                # list the view renders, so taps send the verbatim
                # label just like the deck does.
                picked = List.fold(buttons(m), { col: 9, token: "" }, |acc, token| {
                    width = List.len(Str.to_utf8(token))
                    hit = if x >= acc.col and x < acc.col + width { token } else { acc.token }
                    { col: acc.col + width + 1, token: hit }
                })
                if picked.token == "" { m } else { update(m, 1, picked.token) }
            } else { m }
        }
        Err(_) => m
    }
}

# Score is play points plus the win bonus, minus hint debt and five
# per retry, floored at zero - so hints and reset-farming are paid
# for in the number that gets graded.
score : Model -> U64
score = |m| {
    raw = m.points + (if m.phase == "won" { 100 + 10 * List.len(m.fox) + List.len(m.stock) } else { 0 })
    penalty = m.debt + 5 * m.retries
    if raw > penalty { raw - penalty } else { 0 }
}

grade : Model -> Str
grade = |m| {
    s = score(m)
    if m.phase == "won" {
        if s >= 200 { "S" } else if s >= 175 { "A" } else if s >= 150 { "B" } else if s >= 120 { "C" } else if s >= 90 { "D" } else { "F" }
    } else if m.phase == "draw" {
        if s >= 120 { "C" } else if s >= 90 { "D" } else { "F" }
    } else if m.phase == "lost" {
        if s >= 90 { "D" } else { "F" }
    } else { "-" }
}

# Fixed ten lines so the Buttons row is always row 9 for pointer
# play: title, goal/danger, table, three rack rows, reply, status,
# controls, buttons. The Buttons labels are verbatim commands.
view : Model -> Str
view = |m| {
    title = "ORCHARD EIGHTS  Level ${(m.level + 1).to_str()}  Deal ${m.seed.to_str()}  Turn ${m.turn.to_str()}  ${score(m).to_str()} pts"
    goal = "GOAL: empty your hand before the fox empties theirs. DANGER: fox at 2 or fewer, or a mutual block holding more cards, loses."
    table = "Top ${face(m.top)}  Suit ${suit(m.active)}  Wild call ${suit(m.choice)}  Fox ${List.len(m.fox).to_str()}  Stock ${List.len(m.stock).to_str()}  Streak ${m.streak.to_str()}  Debt ${m.debt.to_str()}  Hints ${(3 - m.hints).to_str()} left  Retries ${m.retries.to_str()}"
    cards = "${rack(m, 0)}\n${rack(m, 1)}\n${rack(m, 2)}"
    status =
        if m.phase == "won" { "WON Grade ${grade(m)} ${score(m).to_str()} pts - next deals level ${(if m.level >= 5 { 6 } else { m.level + 2 }).to_str()} (one more card to shed) or reset replays; debt/retries survive" }
        else if m.phase == "lost" { "LOST Grade ${grade(m)} ${score(m).to_str()} pts - reset retries deal ${m.seed.to_str()} at level ${(if m.level > 0 { m.level } else { 1 }).to_str()}; next is not earned" }
        else if m.phase == "draw" { "DRAW Grade ${grade(m)} ${score(m).to_str()} pts - next deals level ${(m.level + 1).to_str()} again or reset replays; debt/retries survive" }
        else if danger(m) and List.len(m.fox) <= 2 { "DANGER: fox has ${List.len(m.fox).to_str()} card(s) and can go out soon - play your * cards fast!" }
        else if danger(m) { "DANGER: stock empty and you hold ${List.len(m.hand).to_str()} vs fox ${List.len(m.fox).to_str()} - a mutual block loses." }
        else if blocked(m) { if List.len(m.stock) == 0 { "Blocked, stock empty: draw passes (fewer cards wins a mutual block)." } else { "Blocked: no * card fits - draw draws one and ends your turn." } }
        else { "Play a * card matching rank or suit ${suit(m.active)}; 8 is wild (suit calls its suit before you play it)." }
    button_row = List.fold(buttons(m), "Buttons:", |acc, token| "${acc} ${token}")
    "${title}\n${goal}\n${table}\n${cards}\n${m.reply}\n${status}\na/d move  w suit  x play  z draw  h hint (max 3, debt)  r reset  ? help  (* playable, > selected)\n${button_row}"
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m|
    "{\"seed\":${m.seed.to_str()},\"level\":${(m.level + 1).to_str()},\"turn\":${m.turn.to_str()},\"hand\":${List.len(m.hand).to_str()},\"rival\":${List.len(m.fox).to_str()},\"debt\":${m.debt.to_str()},\"hints\":${m.hints.to_str()},\"retries\":${m.retries.to_str()},\"grade\":\"${grade(m)}\",\"score\":${score(m).to_str()},\"app_result\":{\"app_id\":\"orchard-eights\",\"result_kind\":\"match\",\"players\":[\"grower\",\"fox\"],\"score\":${score(m).to_str()},\"outcome\":\"${m.phase}\",\"summary\":\"Orchard Eights level ${(m.level + 1).to_str()} ${m.phase} grade ${grade(m)} in ${m.turn.to_str()} turns\"}}"

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

# Two-byte version, one byte each for deal, cursor and choice. Each
# journal entry stores the legal input and the pre-action selection.
# Level, hint debt, hints used and retries are an additive "!xxxx"
# suffix (level, debt/5, hints, retries as symbols) present only when
# any of them is non-zero, so a default-state snapshot is
# byte-identical to the legacy E2 form and legacy snapshots restore
# unchanged - while debt and retries can no longer be shed by
# restoring. Forged suffixes are bounded to reachable values: level
# at most 5, debt a multiple of 5 up to the 150 cap and at least the
# cumulative charge for the hints claimed, hints at most 3, retries
# at most 63, and the all-zero suffix is rejected as non-canonical
# by the snapshot-equality check below.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m| {
    base = "E2${symbol(m.seed)}${symbol(m.pos)}${symbol(m.choice)}${m.journal}"
    if m.level == 0 and m.debt == 0 and m.hints == 0 and m.retries == 0 {
        base
    } else {
        "${base}!${symbol(m.level)}${symbol(m.debt / 5)}${symbol(m.hints)}${symbol(m.retries)}"
    }
}

hint_floor : U64 -> U64
hint_floor = |hints| if hints == 0 { 0 } else if hints == 1 { 5 } else if hints == 2 { 20 } else { 50 }

restore_base : Str, U64, U64, U64, U64, Str -> Model
restore_base = |base, level, debt, hints, retries, text| {
    bytes = Str.to_utf8(base)
    n = List.len(bytes)
    if n < 5 or n > 116 or n % 3 != 2 or number(bytes, 2) > 63 {
        init(0)
    } else {
        steps = List.map_with_index(bytes, |_b, i| i)
        replay = List.fold(steps, deal(number(bytes, 2), level, debt, hints, retries), |m, i|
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

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    match Str.split_on(text, "!") {
        [base] => restore_base(base, 0, 0, 0, 0, text)
        [base, suffix] => {
            bytes = Str.to_utf8(suffix)
            level = number(bytes, 0)
            debt = number(bytes, 1) * 5
            hints = number(bytes, 2)
            retries = number(bytes, 3)
            if List.len(bytes) != 4 or level > 5 or debt > 150 or hints > 3 or retries > 63 or debt < hint_floor(hints) {
                init(0)
            } else {
                restore_base(base, level, debt, hints, retries, text)
            }
        }
        _ => init(0)
    }
}

play : Model, Str -> Model
play = |start, tape| Tape.play(start, tape, |m, key| update(m, 1, key))

# "?" is help now (reply only, no turn spent); cursor moves are free.
expect Str.contains(update(init(5), 1, "?").reply, "Help:") and update(init(5), 1, "?").turn == 0 and play(init(0), "da") == init(0)
# Reset retries the same deal but counts a retry, so it is no longer
# a free identical restart.
expect update(init(39), 1, "reset").seed == 39 and update(init(39), 1, "reset").retries == 1 and update(init(39), 1, "reset").hand == init(39).hand and restore("wrong") == init(0)
expect restore("E2???") == init(0) and restore("E2ABA?xx?") == init(0)
# Snapshot roundtrip: gameplay state, cursor and wild call restore
# exactly. The reply is transient feedback (here an invalid play at
# some seeds) and is not journalled, so it alone may differ.
expect List.all([0, 1, 13, 31, 63], |seed| {
    mid = play(init(seed), "dxwda")
    back = restore(snapshot(mid))
    snapshot(back) == snapshot(mid) and back.hand == mid.hand and back.fox == mid.fox and back.top == mid.top and back.turn == mid.turn and back.points == mid.points and back.pos == mid.pos and back.choice == mid.choice and back.level == mid.level and back.debt == mid.debt and back.hints == mid.hints and back.retries == mid.retries
})
# Legacy E2 snapshots from before the reply/feedback changes restore.
expect restore("E2AAAxAA") == play(init(0), "x") and restore("E2AAAxAAxAAxAAxAAxAA").phase == "won"
expect won.phase == "won" and restore(snapshot(won)) == won
# Commands that are not live after the win are loud ERRORs and change
# nothing but the reply; reset replays with a retry counted.
expect Str.contains(play(won, "awdxxz").reply, "ERROR: game over") and play(won, "awdxxz").phase == "won" and play(won, "awdxxz").turn == won.turn and play(won, "awdxxz").journal == won.journal and update(won, 1, "reset").retries == 1 and update(won, 1, "reset").hand == init(0).hand
expect restore("${snapshot(won)}xAA") == init(0)

won = play(init(0), "xxxxx")
expect won.turn == 5 and score(won) == 203 and List.len(won.fox) == 1 and won.hand == []
# A win is not a dead end: next deals the next pack one level up
# (six cards to shed, twelve in stock), reset replays this deal.
expect update(won, 1, "next").seed == 1 and update(won, 1, "next").level == 1 and List.len(update(won, 1, "next").hand) == 6 and List.len(update(won, 1, "next").stock) == 12 and update(won, 1, "n").level == 1 and Str.contains(view(won), "WON Grade S") and Str.contains(view(won), "Buttons: next reset help")
# Lose to completion on the teaching deal: waste the wild early and
# the fox goes out on turn five.
lost = play(init(0), "xxxaxz")
expect lost.phase == "lost" and lost.turn == 5 and lost.fox == [] and restore(snapshot(lost)) == lost
# A loss earns no next (no seed shopping past a defeat): it is an
# ERROR that changes nothing; reset retries, play is an ERROR.
expect Str.contains(update(lost, 1, "next").reply, "ERROR: next is earned") and update(lost, 1, "next").phase == "lost" and update(lost, 1, "next").seed == 0 and update(lost, 1, "reset").retries == 1 and update(lost, 1, "reset").hand == init(0).hand and Str.contains(play(lost, "x").reply, "ERROR: game over") and play(lost, "x").turn == lost.turn and Str.contains(view(lost), "LOST Grade F") and Str.contains(view(lost), "Buttons: reset help")
# Invalid input explains itself and spends no turn/journal/points.
expect Str.contains(play(init(0), "z").reply, "No draw") and play(init(0), "z").turn == 0 and play(init(0), "z").journal == ""
expect Str.contains(play(init(0), "dx").reply, "Can't play 3D") and play(init(0), "dx").hand == play(init(0), "d").hand and play(init(0), "dx").turn == 0
expect Str.contains(update(init(0), 1, "bogus").reply, "ERROR: unknown command") and update(init(0), 1, "bogus").turn == 0 and update(init(0), 1, "bogus").hand == init(0).hand
expect play(init(0), "x").top == 9
expect {
    m = init(0)
    stuck = { ..m, hand: [13], fox: [18], stock: [] }
    drawn = update(stuck, 1, "z")
    drawn.phase == "draw" and update(drawn, 1, "next").seed == 1 and update(drawn, 1, "next").level == 0 and update(drawn, 1, "next").hand == init(1).hand and Str.contains(view(drawn), "DRAW Grade F") and Str.contains(view(drawn), "Buttons: next reset help")
}
expect {
    m = init(0)
    after = play({ ..m, hand: [33, 8], fox: [18, 19] }, "wx")
    after.active == 1 and after.top == 33 and List.len(after.fox) == 3
}

# GOAL/DANGER and the verbatim live Buttons row are always in view;
# the fox at two cards (after xxx on the teaching deal) raises the
# status DANGER. At the open the selected 2H fits and an 8 is held,
# so suit and play are live and draw/next are not offered.
expect Str.contains(view(init(0)), "GOAL: empty your hand") and Str.contains(view(init(0)), "Buttons: < > suit play hint reset help")
expect !Str.contains(view(init(0)), "DANGER: fox has") and Str.contains(view(play(init(0), "xxx")), "DANGER: fox has 2")
# Text commands and button labels are the same actions as the keys,
# case-insensitively, for the text box / terminal.
expect update(init(0), 1, "Play") == play(init(0), "x") and update(init(0), 1, "DRAW") == play(init(0), "z")
expect update(init(0), 1, ">").pos == 1 and update(init(0), 1, "<").pos == 4 and update(init(0), 1, "Suit").choice == 1
# next mid-deal is not earned (no skipping/shopping deals); reset
# mid-deal retries with a retry counted.
expect Str.contains(update(init(0), 1, "Next").reply, "ERROR: next is earned") and update(init(0), 1, "Next").hand == init(0).hand and update(play(init(0), "x"), 1, "Reset").retries == 1 and update(play(init(0), "x"), 1, "Reset").hand == init(0).hand
expect Str.contains(update(init(0), 1, "Help").reply, "h/hint") and update(init(0), 1, "hint") == update(init(0), 1, "h")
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
# Row 9 columns follow the rendered row: at the open hint is 23-26,
# reset 28-32, help 34-37; on the win row next is 9-12.
expect update(init(0), 1, click_at("24", "9")) == update(init(0), 1, "hint")
expect update(won, 1, click_at("10", "9")).level == 1 and update(won, 1, click_at("10", "9")).seed == 1
expect update(play(init(0), "x"), 1, click_at("30", "9")).retries == 1 and update(play(init(0), "x"), 1, click_at("30", "9")).hand == init(0).hand
expect Str.contains(update(init(0), 1, click_at("35", "9")).reply, "Help:")
expect update(init(0), 1, click_at("7", "0")) == init(0)
expect Str.contains(view(init(0)), "Buttons:") and Str.contains(view(init(0)), "pts")
# Live points: a play scores at once, a wild scores extra, streak
# pays, and the reply shows the exchange with its points.
expect play(init(0), "x").points == 10 and play(init(0), "xxxx").points == 50
expect Str.contains(play(init(0), "x").reply, "You 2H +10; Fox 2D")

# Junk and extra arguments are loud and mutate nothing; suit with no
# 8 held is not a live command either.
expect Str.contains(update(init(0), 1, "play now").reply, "ERROR: extra arguments") and update(init(0), 1, "play now").hand == init(0).hand and update(init(0), 1, "play now").turn == 0 and update(init(0), 1, "play now").journal == ""
expect Str.contains(update(init(0), 1, "").reply, "ERROR: empty command") and update(init(0), 1, "").hand == init(0).hand
expect Str.contains(update({ ..init(0), hand: [8, 13] }, 1, "suit").reply, "ERROR: no 8") and update({ ..init(0), hand: [8, 13] }, 1, "suit").choice == 0
# Button-only play with the verbatim labels wins and loses.
expect List.fold(["play", "play", "play", "play", "play"], init(0), |m, token| update(m, 1, token)).phase == "won"
expect List.fold(["play", "play", "play", "<", "play", "draw"], init(0), |m, token| update(m, 1, token)).phase == "lost"
# A blocked lone card offers draw (not play/suit/moves) on the row.
expect Str.contains(view({ ..init(0), hand: [13] }), "Buttons: draw hint reset help")
# Hints are capped at three with escalating debt 5/15/30; the fourth
# is an ERROR and charges nothing.
expect {
    h3 = play(init(0), "hhh")
    h4 = update(h3, 1, "hint")
    h3.hints == 3 and h3.debt == 50 and Str.contains(h4.reply, "ERROR: hint limit") and h4.debt == 50 and h4.hints == 3 and h4.hand == h3.hand
}
# Debt survives reset (hints refresh, debt and the retry do not
# shed), next after a hinted win, and a snapshot restore; it is
# deducted from the graded score (203 - 5 = 198, grade A not S).
expect {
    hinted = update(init(0), 1, "hint")
    retried = update(hinted, 1, "reset")
    retried.debt == 5 and retried.hints == 0 and retried.retries == 1 and update(retried, 1, "hint").debt == 10
}
expect {
    hinted_win = play(update(init(0), 1, "hint"), "xxxxx")
    hinted_win.phase == "won" and score(hinted_win) == 198 and grade(hinted_win) == "A" and update(hinted_win, 1, "next").debt == 5 and update(hinted_win, 1, "next").hints == 0 and update(hinted_win, 1, "next").level == 1
}
# Reset-farming is paid for: two retries then the teaching win is
# 203 - 10 = 193, grade A.
expect play(init(0), "rrxxxxx").phase == "won" and score(play(init(0), "rrxxxxx")) == 193 and grade(play(init(0), "rrxxxxx")) == "A" and play(init(0), "rrxxxxx").retries == 2
# Default-state snapshots are byte-identical to legacy E2; the
# suffix appears only with level/debt/hints/retries and restores
# them (hint at the open: E2AAA + ! level0 debt1x5 hints1 retries0).
expect snapshot(init(0)) == "E2AAA" and snapshot(won) == "E2AAAxAAxAAxAAxAAxAA" and snapshot(update(init(0), 1, "hint")) == "E2AAA!ABBA"
expect restore("E2AAA!ABBA").debt == 5 and restore("E2AAA!ABBA").hints == 1 and restore(snapshot(play(init(0), "rrx"))).retries == 2 and restore(snapshot(play(init(0), "rrx"))).turn == 1
# Forged suffixes outside reachable bounds restore as a fresh game:
# level 6, hints 3 with no debt paid, and the non-canonical
# all-zero suffix.
expect restore("E2AAA!GAAA") == init(0) and restore("E2AAA!AADA") == init(0) and restore("E2AAA!AAAA") == init(0)
# Level play to completion: the level-2 deal (seed 1, six cards)
# wins for 229/grade S and next escalates again; the same deal can
# be lost, and reset after that loss eases back to level 1 with the
# retry counted.
expect {
    level_win = play(deal(1, 1, 0, 0, 0), "aaxdxzddxdxxaxx")
    level_win.phase == "won" and level_win.turn == 8 and score(level_win) == 229 and grade(level_win) == "S" and update(level_win, 1, "next").level == 2 and List.len(update(level_win, 1, "next").hand) == 7 and restore(snapshot(level_win)) == level_win
}
expect {
    level_lost = play(deal(1, 1, 0, 0, 0), "aaxxaxdxz")
    eased = update(level_lost, 1, "reset")
    level_lost.phase == "lost" and level_lost.turn == 5 and eased.level == 0 and eased.seed == 1 and eased.retries == 1 and List.len(eased.hand) == 5 and restore(snapshot(level_lost)) == level_lost
}
# Records carry level/debt/grade and no hidden-hand leak.
expect Str.contains(records(won), "\"grade\":\"S\"") and Str.contains(records(won), "\"level\":1") and Str.contains(records(lost), "\"grade\":\"F\"")

# Oracle (R4.16): selectable difficulty updates emitted Cohort fields in records().
expect {
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
