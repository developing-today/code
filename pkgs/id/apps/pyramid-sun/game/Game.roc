import primitives.Cohort
# Pyramid Sun. Remove open pairs worth thirteen before dusk.
import cards.Cards
Model : {
    difficulty : Str,
    seed : U64, pos : U64, choice : U64, journal : Str,
    cards : List(U64), reserve : List(U64), turn : U64,
    cleared : U64, phase : Str, undos : U64, notice : Str, lap : U64,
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

# Shared legacy teaching-deal permutation; keep the game's own encoding.
shuffle : List(U64), U64 -> List(U64)
shuffle = Cards.midway_teaching_shuffle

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

byte_at : List(U8), U64 -> U64
byte_at = |bytes, i| match List.get(bytes, i) {
    Ok(b) => b.to_u64()
    Err(_) => 0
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
        difficulty: "normal",
        seed: deal, pos: 6, choice: 10, journal: "",
        cards: cards, reserve: reserve, turn: 0, cleared: 0, phase: "in_progress",
        undos: 0, notice: "", lap: 0,
    }
}

free : Model, U64 -> Bool
free = |m, i| {
    offset = if i == 0 { 1 } else if i < 3 { 2 } else { 3 }
    at(m.cards, i) != 0 and (i >= 6 or (at(m.cards, i + offset) == 0 and at(m.cards, i + offset + 1) == 0))
}

# A clearing move exists when an open card is a king, pairs with
# another open card, or pairs with any card on the sun wheel (the
# wheel can always rotate that card to the front). Without one the
# deal is stranded: covered cards can never open.
has_move : Model -> Bool
has_move = |m| {
    cells = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]
    rank = |i| at(m.cards, i) / 4
    List.any(cells, |i|
        free(m, i) and (rank(i) == 13
            or List.any(cells, |j| j != i and free(m, j) and rank(i) + rank(j) == 13)
            or List.any(m.reserve, |c| c != 0 and rank(i) + c / 4 == 13))
    )
}

# Distinct open cards that can clear now or via the wheel. One
# remaining route is a danger state worth naming in the view.
playable : Model -> U64
playable = |m| {
    cells = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]
    rank = |i| at(m.cards, i) / 4
    List.fold(cells, 0, |n, i|
        if free(m, i) and (rank(i) == 13
            or List.any(cells, |j| j != i and free(m, j) and rank(i) + rank(j) == 13)
            or List.any(m.reserve, |c| c != 0 and rank(i) + c / 4 == 13)) { n + 1 } else { n }
    )
}

# Escalation by deal tier: later tiers have a tighter par for the
# victory bonus and fewer hint/undo assists. Wrapping past deal 64
# starts a new lap with one less daylight (floor 10, still above
# the 9-daylight hardest deal) and one fewer assist (floor 1), so
# the campaign keeps tightening instead of resetting to easiest.
# Lap 0 keeps daylight 12, so legacy saves keep their phase.
par : Model -> U64
par = |m| 12 - m.seed / 16

daylight : Model -> U64
daylight = |m| if m.lap >= 2 { 10 } else { 12 - m.lap }

assist_cap : Model -> U64
assist_cap = |m| {
    base = if m.seed / 16 == 0 { 3 } else if m.seed / 16 == 3 { 1 } else { 2 }
    if m.lap >= base { 1 } else { base - m.lap }
}

# Hints are journaled paid actions, so the count survives saves.
hints_used : Model -> U64
hints_used = |m| List.fold(Str.to_utf8(m.journal), 0, |n, b| if b == 104 { n + 1 } else { n })

position : Model, U64, U64 -> Model
position = |m, pos, choice| {
    valid = choice == 10 or (choice < 10 and free(m, choice) and at(m.cards, choice) / 4 != 13)
    if m.phase == "in_progress" and pos < 10 and valid { { ..m, pos: pos, choice: choice } } else { m }
}

# Removal, a wheel turn, or a hint consumes daylight. Clear the old
# selection on any of them, so a save never points at a removed card.
# Clearing the last card on the last daylight still wins; running
# out of daylight loses at dusk, and a board with no clearing move
# left loses stranded instead of dead-ending.
pay : Model, Str, List(U64), List(U64), U64 -> Model
pay = |m, key, cards, reserve, count| {
    turn = m.turn + 1
    cleared = m.cleared + count
    board = { ..m, cards: cards, reserve: reserve }
    phase =
        if cleared == 10 { "cleared" }
        else if turn == daylight(m) { "dusk" }
        else if !has_move(board) { "stranded" }
        else { "in_progress" }
    {
        ..m, cards: cards, reserve: reserve, cleared: cleared, turn: turn, choice: 10, phase: phase,
        journal: "${m.journal}${key}${symbol(m.pos)}${symbol(m.choice)}", notice: "",
    }
}

act : Model, Str -> Model
act = |m, key| {
    rank = at(m.cards, m.pos) / 4
    sun = at(m.reserve, 0)
    if key == "w" {
        if sun == 0 {
            { ..m, notice: "Sun wheel is empty - nothing to rotate, no daylight spent" }
        } else {
            pay(m, key, m.cards, List.append(List.drop_first(m.reserve, 1), sun), 0)
        }
    } else if rank == 0 {
        { ..m, notice: "Empty slot - move to a card first" }
    } else if !free(m, m.pos) {
        { ..m, notice: "Covered card - clear both cards below it first" }
    } else if key == "z" {
        if sun == 0 {
            { ..m, notice: "Sun wheel is empty - no sun card to pair with" }
        } else if rank + sun / 4 != 13 {
            { ..m, notice: "Sun pair must sum to 13 - cursor ${rank.to_str()} + sun ${(sun / 4).to_str()} = ${(rank + sun / 4).to_str()}" }
        } else {
            pay(m, key, put(m.cards, m.pos, 0), List.drop_first(m.reserve, 1), 1)
        }
    } else if rank == 13 {
        pay(m, key, put(m.cards, m.pos, 0), m.reserve, 1)
    } else if m.choice == m.pos {
        { ..m, choice: 10, notice: "Pin cleared" }
    } else if m.choice == 10 {
        { ..m, choice: m.pos, notice: "Pinned ${face(at(m.cards, m.pos))} - pick an open partner summing to 13" }
    } else if rank + at(m.cards, m.choice) / 4 == 13 {
        pay(m, key, put(put(m.cards, m.pos, 0), m.choice, 0), m.reserve, 2)
    } else {
        pin_rank = at(m.cards, m.choice) / 4
        { ..m, notice: "Pair must sum to 13 - pin ${pin_rank.to_str()} + cursor ${rank.to_str()} = ${(pin_rank + rank).to_str()}; pin kept" }
    }
}

# Typed commands are case-insensitive and may carry the button
# brackets/spaces, so every declared label works exactly as typed
# in the text box and the Quake terminal alike.
normalize : Str -> Str
normalize = |raw| {
    kept = List.keep_if(Str.to_utf8(raw), |b| b != 32 and b != 9 and b != 91 and b != 93)
    lowered = List.map(kept, |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    match Str.from_utf8(lowered) {
        Ok(word) => word
        Err(_) => ""
    }
}

# Word/button aliases canonicalise to the tape keys, so the journal
# and snapshot replay are unchanged. Legacy two-word button labels
# (spaces stripped by normalize) keep working too. Unknown words
# canonicalise to "" so update can reject them with a notice.
canonical : Str -> Str
canonical = |key|
    if key == "a" or key == "left" or key == "<" or key == "<left" { "a" }
    else if key == "d" or key == "right" or key == ">" or key == ">right" { "d" }
    else if key == "x" or key == "pin" or key == "pair" or key == "king" or key == "unpin" or key == "enter" or key == "space" or key == "select" or key == "pinx" { "x" }
    else if key == "z" or key == "sun" or key == "usesun" or key == "sunz" { "z" }
    else if key == "w" or key == "rotate" or key == "wheel" or key == "turnwheel" or key == "rotatew" { "w" }
    else if key == "h" or key == "hint" or key == "hinthint" { "h" }
    else if key == "undo" or key == "u" or key == "undoundo" or key == "takeback" { "undo" }
    else if key == "reset" or key == "restart" or key == "retry" or key == "resetreset" { "reset" }
    else if key == "next" or key == "nextnext" or key == "newdeal" or key == "continue" { "next" }
    else { "" }

# Hint moves the cursor to a free king, else a free card that pairs
# with the front sun card, else a free card that pairs with another
# free card, else a free card whose partner waits on the wheel.
hint_target : Model -> U64
hint_target = |m| {
    cells = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]
    rank = |i| at(m.cards, i) / 4
    kings = List.keep_if(cells, |i| free(m, i) and rank(i) == 13)
    sun = List.keep_if(cells, |i| free(m, i) and at(m.reserve, 0) != 0 and rank(i) + at(m.reserve, 0) / 4 == 13)
    pairs = List.keep_if(cells, |i| free(m, i) and List.any(cells, |j| j != i and free(m, j) and rank(i) + rank(j) == 13))
    wheel = List.keep_if(cells, |i| free(m, i) and List.any(m.reserve, |c| c != 0 and rank(i) + c / 4 == 13))
    List.first(List.concat(List.concat(List.concat(kings, sun), pairs), wheel)) ?? m.pos
}

# A hint is a real assist, so it costs one daylight and 5 score,
# is capped per deal, clears any pin, and is journaled like any
# paid action. It never spends the last daylight. When the cursor
# already sits on the hinted card the advice is free, even at the
# cap or on the last daylight, since nothing is spent or revealed
# beyond the visible board and status line.
hint : Model -> Model
hint = |m| {
    target = hint_target(m)
    rank = at(m.cards, target) / 4
    cells = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]
    paired = List.any(cells, |j| j != target and free(m, j) and rank + at(m.cards, j) / 4 == 13)
    advice =
        if rank == 13 { "king at the cursor - Pin clears it alone" }
        else if at(m.reserve, 0) != 0 and rank + at(m.reserve, 0) / 4 == 13 { "cursor pairs with the front sun card - Sun clears it" }
        else if paired { "pin the cursor, then pick its open partner summing to 13" }
        else { "rotate the sun wheel to bring this card's partner to the front, then Sun" }
    if target == m.pos {
        { ..m, notice: "Hint: cursor already on a playable card - ${advice}; no daylight spent" }
    } else if hints_used(m) >= assist_cap(m) {
        { ..m, notice: "Hint limit reached (${assist_cap(m).to_str()} this deal) - no daylight spent" }
    } else if m.turn >= daylight(m) - 1 {
        { ..m, notice: "Hint would spend the last daylight - pair or clear the king now" }
    } else {
        moved = { ..pay(m, "h", m.cards, m.reserve, 0), pos: target }
        { ..moved, notice: "Hint ${(hints_used(m) + 1).to_str()}/${assist_cap(m).to_str()} (-1 daylight, -5 score): ${advice}" }
    }
}

# Undo replays the journal without its last entry. It is capped
# per deal and costs 10 score each, and the count is carried in
# the snapshot suffix so save/restore cannot farm more undos.
undo_step : Model -> Model
undo_step = |m| {
    bytes = Str.to_utf8(m.journal)
    kept = List.drop_last(bytes, 3)
    steps = List.map_with_index(kept, |_b, i| i)
    replayed = List.fold(steps, { ..init(m.seed), lap: m.lap }, |state, i|
        if i % 3 == 0 {
            prior = position(state, number(kept, i + 1), number(kept, i + 2))
            update(prior, 1, char_at(kept, i))
        } else {
            state
        }
    )
    { ..replayed, undos: m.undos + 1, lap: m.lap, notice: "Undid last action - undo ${(m.undos + 1).to_str()}/${assist_cap(m).to_str()}, -10 score each" }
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
        Ok(id_diff_d) => { ..m, difficulty: id_diff_d, notice: "Difficulty: ${id_diff_d}" }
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
id_raw_update = |m, _pid, raw| {
    word = normalize(raw)
    key = canonical(word)
    unknown = if word == "" { "Unknown command - use the Buttons row" } else { "Unknown command '${word}' - use the Buttons row" }
    if key == "" {
        { ..m, notice: unknown }
    } else if key == "reset" {
        { ..init(m.seed), lap: m.lap }
    } else if key == "undo" {
        if m.journal == "" {
            { ..m, notice: "Nothing to undo yet" }
        } else if m.undos >= assist_cap(m) {
            { ..m, notice: "Undo limit reached (${assist_cap(m).to_str()} this deal) - Reset retries the same deal" }
        } else {
            undo_step(m)
        }
    } else if key == "next" {
        if m.phase == "in_progress" {
            { ..m, notice: "Next unlocks after a win, dusk, or stranded end - Reset retries this deal" }
        } else if m.seed == 63 {
            next_lap = if m.lap >= 2 { 2 } else { m.lap + 1 }
            { ..init(0), lap: next_lap }
        } else {
            { ..init(m.seed + 1), lap: m.lap }
        }
    } else if m.phase != "in_progress" {
        { ..m, notice: "Deal over - Next for a new deal, Undo to take back, or Reset to retry" }
    } else if key == "h" {
        hint(m)
    } else if key == "a" {
        { ..m, pos: (m.pos + 9) % 10, notice: "" }
    } else if key == "d" {
        { ..m, pos: (m.pos + 1) % 10, notice: "" }
    } else {
        act(m, key)
    }
}

# Ten per cleared card, five per daylight under par on a win,
# minus ten per undo and five per hint, never below zero. The
# hint tax keeps assists costly even once the par bonus is gone.
score : Model -> U64
score = |m| {
    bonus = if m.phase == "cleared" and m.turn < par(m) { 5 * (par(m) - m.turn) } else { 0 }
    gross = 10 * m.cleared + bonus
    penalty = 10 * m.undos + 5 * hints_used(m)
    if penalty >= gross { 0 } else { gross - penalty }
}

# End-of-deal grade against par: S is a clean win three or more
# daylight under par, A any other under-par win, B at par, C/D
# slower wins, D also a near-miss loss, F any other loss. Mid-deal
# there is no grade yet, only the pace line in the view.
grade : Model -> Str
grade = |m|
    if m.phase == "cleared" {
        if m.turn + 3 <= par(m) and m.undos == 0 and hints_used(m) == 0 { "S" }
        else if m.turn < par(m) { "A" }
        else if m.turn == par(m) { "B" }
        else if m.turn <= par(m) + 2 { "C" }
        else { "D" }
    } else if m.phase == "in_progress" {
        "-"
    } else if m.cleared >= 8 {
        "D"
    } else {
        "F"
    }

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
    title = "PYRAMID SUN   Daylight ${m.turn.to_str()}/${daylight(m).to_str()}   Cleared ${m.cleared.to_str()}/10   Score ${score(m).to_str()}"
    goal = "GOAL: Clear all 10 cards by daylight ${daylight(m).to_str()} - open pairs sum to 13, kings clear alone, the front sun card can pair."
    assists = "Deal ${(m.seed + 1).to_str()}/64 Lap ${(m.lap + 1).to_str()} Tier ${(m.seed / 16 + 1).to_str()} Par ${par(m).to_str()}   Hints ${hints_used(m).to_str()}/${assist_cap(m).to_str()} (1 daylight, -5 score each)   Undos ${m.undos.to_str()}/${assist_cap(m).to_str()} (-10 score each)"
    grade_line =
        if m.phase == "in_progress" { "Grade pace: S clean win by daylight ${(par(m) - 3).to_str()}, A under par ${par(m).to_str()}, B at par, C/D slower win" }
        else { "Grade ${grade(m)} - S clean by daylight ${(par(m) - 3).to_str()}, A under par ${par(m).to_str()}, B at par, D near miss, F loss" }
    danger =
        if m.phase == "in_progress" and m.turn == daylight(m) - 1 { "DANGER last daylight: pair or clear the king now - anything else loses at dusk\n" }
        else if m.phase == "in_progress" and m.turn == daylight(m) - 2 { "DANGER: 2 daylight left - finish the pyramid or lose at dusk\n" }
        else if m.phase == "in_progress" and m.cleared < 9 and playable(m) == 1 { "DANGER: only one playable card remains - check its pair before spending the sun\n" }
        else { "" }
    wheel = if List.len(m.reserve) == 0 { "Sun -- (wheel empty)" } else { List.fold(m.reserve, "Sun", |s, c| "${s} ${face(c)}") }
    top = "        ${row(m, [0])}\n     ${row(m, [1, 2])}"
    base = "   ${row(m, [3, 4, 5])}\n${row(m, [6, 7, 8, 9])}"
    rank = at(m.cards, m.pos) / 4
    pin_rank = at(m.cards, m.choice) / 4
    status =
        if m.phase == "cleared" { "WIN - pyramid cleared before dusk! Score ${score(m).to_str()} Grade ${grade(m)} - Next for deal ${(((m.seed + 1) % 64) + 1).to_str()}, Reset to retry" }
        else if m.phase == "dusk" { "LOSE - dusk fell with ${(10 - m.cleared).to_str()} cards left. Score ${score(m).to_str()} Grade ${grade(m)} - Undo, Next, or Reset" }
        else if m.phase == "stranded" { "LOSE - stranded: no open pair, king, or sun match remains. Score ${score(m).to_str()} Grade ${grade(m)} - Undo, Next, or Reset" }
        else if rank == 0 { "Empty slot" }
        else if !free(m, m.pos) { "Covered below" }
        else if rank == 13 { "Pin clears the king alone" }
        else if m.pos == m.choice { "Pin again to unpin" }
        else if at(m.reserve, 0) != 0 and rank + at(m.reserve, 0) / 4 == 13 { "Sun pairs with the cursor" }
        else if m.choice == 10 { "Pin this card, then pick a partner summing to 13" }
        else if rank + pin_rank == 13 { "Pin pairs with the pinned card" }
        else { "Pinned card needs ${(13 - pin_rank).to_str()} - cursor sums to ${(rank + pin_rank).to_str()}" }
    pin = face(at(m.cards, m.choice))
    notice = if m.notice == "" { "-" } else { m.notice }
    # Only declare a primary button that does what it says: no Pin
    # on an empty/covered slot, and no Pin while another card is
    # pinned and this one does not pair with it (that press only
    # earns the sum notice, so Left/Right are the honest buttons).
    primary =
        if free(m, m.pos) and rank == 13 { " [King]" }
        else if m.pos == m.choice { " [Unpin]" }
        else if m.choice != 10 and free(m, m.pos) and rank + pin_rank == 13 { " [Pair]" }
        else if m.choice == 10 and free(m, m.pos) { " [Pin]" }
        else { "" }
    sun_button = if free(m, m.pos) and at(m.reserve, 0) != 0 and rank + at(m.reserve, 0) / 4 == 13 { " [Sun]" } else { "" }
    rotate_button = if List.len(m.reserve) == 0 { "" } else { " [Rotate]" }
    hint_button = if (hints_used(m) < assist_cap(m) and m.turn < daylight(m) - 1) or hint_target(m) == m.pos { " [Hint]" } else { "" }
    undo_button = if m.journal != "" and m.undos < assist_cap(m) { " [Undo]" } else { "" }
    buttons =
        if m.phase != "in_progress" { "Buttons:${undo_button} [Next] [Reset]" }
        else { "Buttons: [Left] [Right]${primary}${sun_button}${rotate_button}${hint_button}${undo_button} [Reset]" }
    "${title}\n${goal}\n${assists}\n${grade_line}\n${danger}${wheel}\n${top}\n${base}\nPin ${pin}   ${status}\nNotice: ${notice}\nControls: a/d or Left/Right move  x Pin/Pair/King  z Sun  w Rotate  h Hint (1 daylight, -5 score)  Undo (-10 score)  Next (after end)  Reset (same deal)\n${buttons}\nLegend: > cursor  + pin  ! both  A=1 J=11 Q=12 K=13  -- empty"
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
    "{\"turn\":${m.turn.to_str()},\"cleared\":${m.cleared.to_str()},\"score\":${score(m).to_str()},\"app_result\":{\"app_id\":\"pyramid-sun\",\"result_kind\":\"completion\",\"players\":[\"keeper\"],\"score\":${score(m).to_str()},\"outcome\":\"${m.phase}\",\"grade\":\"${grade(m)}\",\"lap\":${m.lap.to_str()},\"summary\":\"Pyramid Sun ${m.cleared.to_str()} of 10 cleared\"}}"

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

# Two-byte version, one byte each for deal, cursor and choice. Each
# journal entry stores the legal input and the pre-action selection.
# Additive suffixes: "!N" (N = undos used, 1-3) appears only after
# an undo and "~L" (L = lap, 1-2) only on later laps, so legacy
# S2 saves restore byte-for-byte as before. The
# transient notice is not saved. Replay must reproduce the exact
# text, so illegal or forged journal entries are rejected.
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
    suffix = if m.undos == 0 { "" } else { "!${m.undos.to_str()}" }
    lap_suffix = if m.lap == 0 { "" } else { "~${m.lap.to_str()}" }
    "S2${symbol(m.seed)}${symbol(m.pos)}${symbol(m.choice)}${m.journal}${suffix}${lap_suffix}"
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    lap_at = if n >= 2 { n - 2 } else { 0 }
    has_lap = n >= 2 and byte_at(bytes, lap_at) == 126
    last = if n >= 1 { byte_at(bytes, n - 1) } else { 0 }
    valid_lap = !has_lap or (last >= 49 and last <= 50)
    lap = if has_lap and valid_lap { last - 48 } else { 0 }
    core_len = if has_lap { n - 2 } else { n }
    undo_at = if core_len >= 2 { core_len - 2 } else { 0 }
    has_suffix = core_len >= 2 and byte_at(bytes, undo_at) == 33
    undo_digit = if core_len >= 1 { byte_at(bytes, core_len - 1) } else { 0 }
    valid_suffix = !has_suffix or (undo_digit >= 49 and undo_digit <= 51)
    base_len = if has_suffix { core_len - 2 } else { core_len }
    undos = if has_suffix and valid_suffix { undo_digit - 48 } else { 0 }
    rejected = { ..init(0), notice: "Save rejected - fresh deal 1" }
    if base_len < 5 or base_len > 41 or base_len % 3 != 2 or !valid_suffix or !valid_lap {
        rejected
    } else {
        steps = List.map_with_index(bytes, |_b, i| i)
        replay = List.fold(steps, { ..init(number(bytes, 2)), lap: lap }, |m, i|
            if i >= 5 and i < base_len and i % 3 == 2 {
                prior = position(m, number(bytes, i + 1), number(bytes, i + 2))
                update(prior, 1, char_at(bytes, i))
            } else {
                m
            }
        )
        candidate = { ..position(replay, number(bytes, 3), number(bytes, 4)), undos: undos, lap: lap }
        if snapshot(candidate) == text { candidate } else { rejected }
    }
}

play : Model, Str -> Model
play = |start, tape| {
    bytes = Str.to_utf8(tape)
    List.fold(List.map_with_index(bytes, |_v, i| char_at(bytes, i)), start, |m, key| update(m, 1, key))
}

expect snapshot(update(init(5), 1, "?")) == snapshot(init(5))
    and Str.contains(update(init(5), 1, "?").notice, "Unknown command")
    and play(init(0), "da") == init(0)
expect update(init(39), 1, "reset") == init(39)
    and restore("wrong").seed == 0 and restore("wrong").turn == 0
    and Str.contains(restore("wrong").notice, "Save rejected")
expect restore("S2???").turn == 0 and Str.contains(restore("S2???").notice, "Save rejected")
    and restore("S2ABA?xx?").turn == 0 and Str.contains(restore("S2ABA?xx?").notice, "Save rejected")
expect List.all([0, 1, 13, 31, 63], |seed| {
    mid = play(init(seed), "dxwda")
    restore(snapshot(mid)) == mid
})
expect won.phase == "cleared" and snapshot(restore(snapshot(won))) == snapshot(won)
    and restore(snapshot(won)).phase == "cleared" and score(restore(snapshot(won))) == 130
expect snapshot(play(won, "awdxxz")) == snapshot(won)
    and Str.contains(play(won, "a").notice, "Deal over")
    and update(won, 1, "reset") == init(0)
expect restore("${snapshot(won)}xAA").turn == 0
    and Str.contains(restore("${snapshot(won)}xAA").notice, "Save rejected")

won = play(init(0), "xdxdxdxaaaaxaxazaxaxax")
expect won.turn == 6 and won.cleared == 10 and score(won) == 130
    and Str.contains(view(won), "WIN - pyramid cleared")
    and Str.contains(view(won), "Buttons: [Undo] [Next] [Reset]")
expect play(init(0), "xx").choice == 10 and Str.contains(play(init(0), "xx").notice, "Pin cleared")
expect snapshot(play(init(0), "ax")) == snapshot(play(init(0), "a"))
    and Str.contains(play(init(0), "ax").notice, "Covered card")
expect play(init(0), "xddx").choice == 6 and play(init(0), "xddx").turn == 0
    and Str.contains(play(init(0), "xddx").notice, "Pair must sum to 13")
expect {
    m = play(init(0), "xdx")
    free(m, 3) and !free(m, 4) and score(m) == 20
}
expect {
    dark = play(init(0), "wwwwwwwwwwww")
    dark.phase == "dusk" and score(dark) == 0 and restore(snapshot(dark)) == dark
    and Str.contains(view(dark), "LOSE - dusk fell with 10 cards left")
    and update(dark, 1, "next") == init(1)
}
expect {
    pin = play(init(0), "xdxdx")
    snapshot(restore(snapshot(pin))) == snapshot(pin) and pin.choice == 8
    and Str.contains(pin.notice, "Pinned")
}

# Oracle: goal, controls and legend name every command and glyph
# without ANSI escapes; the Buttons row is state-aware.
expect {
    v = view(init(0))
    Str.contains(v, "GOAL: Clear all 10 cards by daylight 12")
    and Str.contains(v, "Controls: a/d or Left/Right move  x Pin/Pair/King  z Sun  w Rotate  h Hint (1 daylight, -5 score)  Undo (-10 score)  Next (after end)  Reset (same deal)")
    and Str.contains(v, "Buttons: [Left] [Right] [Pin] [Rotate] [Hint] [Reset]")
    and Str.contains(v, "Legend: > cursor  + pin  ! both  A=1 J=11 Q=12 K=13  -- empty")
    and !Str.contains(v, "\u(001b)")
}

# Oracle: invalid commands change no saved state, explain
# themselves, and reset matches init across seeds.
expect List.all([0, 7, 39, 63], |seed| {
    fresh = init(seed)
    mid = play(fresh, "dxwd")
    snapshot(update(fresh, 1, "?")) == snapshot(fresh)
    and snapshot(update(fresh, 1, "bad")) == snapshot(fresh)
    and snapshot(update(fresh, 1, "")) == snapshot(fresh)
    and snapshot(update(fresh, 1, "p")) == snapshot(fresh)
    and Str.contains(update(fresh, 1, "bad").notice, "Unknown command 'bad'")
    and update(mid, 1, "reset") == fresh
})

# Aliases, next deal, buttons and live score. Every declared label
# works exactly as typed, bracketed and in any case, and legacy
# two-word labels still work.
expect update(init(0), 1, "[LEFT]") == update(init(0), 1, "a")
    and update(init(0), 1, "Right") == update(init(0), 1, "d")
    and update(init(0), 1, "[Pin]") == update(init(0), 1, "x")
    and update(init(0), 1, "Pin x") == update(init(0), 1, "x")
    and update(play(init(0), "xdx"), 1, "[Rotate]") == update(play(init(0), "xdx"), 1, "w")
    and Str.contains(update(init(0), 1, "[Sun]").notice, "Sun pair must sum to 13")
    and Str.contains(update(init(0), 1, "[Undo]").notice, "Nothing to undo")
    and Str.contains(update(init(0), 1, "[Next]").notice, "Next unlocks after")
    and update(init(0), 1, "[Reset]") == init(0)
    and update(won, 1, "[Next]") == init(1)
    and Str.contains(view(init(0)), "Score 0")
    and Str.contains(view(play(init(0), "wwwwwwwwww")), "DANGER: 2 daylight left")
    and Str.contains(view(play(init(0), "wwwwwwwwwww")), "DANGER last daylight")

# Hint costs daylight, is capped, and is free only when the cursor
# already sits on the hinted card. Undo replays without the last
# journal entry, including after dusk, at a score cost.
expect {
    m = init(0)
    hinted = play(m, "ddh")
    free(hinted, hinted.pos) and hinted.pos == 6 and hinted.turn == 1
    and hints_used(hinted) == 1 and Str.contains(hinted.notice, "Hint 1/3 (-1 daylight, -5 score)") and score(hinted) == 0
    and snapshot(restore(snapshot(hinted))) == snapshot(hinted)
    and update(m, 1, "hint").turn == 0
    and Str.contains(update(m, 1, "hint").notice, "already on a playable card")
    and play(m, "ddhddhddhddh").turn == 3
    and Str.contains(play(m, "ddhddhddhddh").notice, "Hint limit reached")
    and Str.contains(update(m, 1, "undo").notice, "Nothing to undo")
    and update(play(m, "xdx"), 1, "undo").cleared == 0
    and update(play(m, "wwwwwwwwwwww"), 1, "undo").phase == "in_progress"
    and snapshot(restore(snapshot(update(play(m, "xdxw"), 1, "undo")))) == snapshot(update(play(m, "xdxw"), 1, "undo"))
}

# Stranded lose to completion: spending the sun on the base strands
# the pyramid, ending the deal instead of dead-ending it.
expect {
    stuck = play(init(0), "wwzddxdxaaaaz")
    stuck.phase == "stranded" and stuck.turn == 5 and stuck.cleared == 4 and score(stuck) == 40
    and Str.contains(view(stuck), "LOSE - stranded")
    and Str.contains(view(stuck), "Buttons: [Undo] [Next] [Reset]")
    and snapshot(play(stuck, "wxz")) == snapshot(stuck)
    and update(stuck, 1, "next") == init(1)
    and update(stuck, 1, "undo").phase == "in_progress"
    and score(update(stuck, 1, "undo")) == 20
    and snapshot(restore(snapshot(stuck))) == snapshot(stuck)
}

# Win on the very last daylight still counts, with no par bonus.
# Derivation: 4 rotates + 2 paid hints (cursor 8, target 6 both
# times) + the 6-action winning tape = turn 12; score is 100
# gross, no par bonus at par, minus 5 per hint = 90.
expect {
    late = play(init(0), "wwwwddhddhxdxdxdxaaaaxaxazaxaxax")
    late.phase == "cleared" and late.turn == 12 and late.cleared == 10 and score(late) == 90
    and hints_used(late) == 2
    and grade(late) == "B" and Str.contains(view(late), "Grade B")
}

# Undo is capped and taxed, the count rides the snapshot suffix,
# and a legacy save without the suffix restores with zero undos.
# Legacy literal derivation: pair ends at cursor 7 with no pin, so
# its save is S2 + A (seed 0) + H (cursor 7) + K (no pin, 10) +
# journal xHG (key x, cursor 7=H, pin 6=G at pay time).
expect {
    pair = play(init(0), "xdx")
    u1 = update(pair, 1, "undo")
    pair2 = play(u1, "xdx")
    u2 = update(pair2, 1, "undo")
    pair3 = play(u2, "xdx")
    u3 = update(pair3, 1, "undo")
    pair4 = play(u3, "xdx")
    capped = update(pair4, 1, "undo")
    u1.undos == 1 and Str.contains(snapshot(u1), "!1")
    and restore(snapshot(u1)).undos == 1
    and score(pair2) == 10 and score(pair3) == 0
    and capped.cleared == 2 and capped.undos == 3
    and Str.contains(capped.notice, "Undo limit reached")
    and !Str.contains(view(capped), "[Undo]")
    and snapshot(pair) == "S2AHKxHG"
    and restore("S2AHKxHG").cleared == 2 and restore("S2AHKxHG").undos == 0
    and Str.contains(restore("S2AHKxHG!9").notice, "Save rejected")
    and Str.contains(restore("S2AHKxHG!0").notice, "Save rejected")
}

# Escalating tiers: tighter par and fewer assists on later deals.
expect par(init(0)) == 12 and par(init(16)) == 11 and par(init(32)) == 10 and par(init(48)) == 9
    and assist_cap(init(0)) == 3 and assist_cap(init(16)) == 2
    and assist_cap(init(32)) == 2 and assist_cap(init(48)) == 1
    and score({ ..init(0), phase: "cleared", turn: 8, cleared: 10 }) == 120
    and score({ ..init(48), phase: "cleared", turn: 8, cleared: 10 }) == 105
    and play(init(48), "aaaaaahaaaaaah").turn == 1
    and Str.contains(play(init(48), "aaaaaahaaaaaah").notice, "Hint limit reached")

# Every rejection explains itself and spends nothing. Eleven
# rotates reach turn 11, the last daylight; the trailing d moves
# the cursor off the hint target (6), so the hint is not free.
expect {
    empty = play(init(0), "xdx")
    dry = { ..init(0), reserve: [] }
    last = play(init(0), "wwwwwwwwwwwd")
    Str.contains(update(empty, 1, "x").notice, "Empty slot")
    and snapshot(update(empty, 1, "x")) == snapshot(empty)
    and Str.contains(update(dry, 1, "w").notice, "Sun wheel is empty")
    and update(dry, 1, "w").turn == 0
    and Str.contains(update(dry, 1, "z").notice, "Sun wheel is empty")
    and Str.contains(update(last, 1, "hint").notice, "Hint would spend the last daylight")
    and update(last, 1, "hint").turn == 11
    and !Str.contains(view(dry), "[Rotate]")
}

# State-aware button labels follow the cursor and pin.
expect Str.contains(view(play(init(0), "x")), "[Unpin]")
    and Str.contains(view(play(init(0), "xd")), "[Pair]")
    and Str.contains(view(play(init(0), "xdxdxdxaaaaxaxa")), "[Sun]")
    and Str.contains(view(play(init(0), "xdxdxdxaaaaxaxazaxaxa")), "[King]")
    and update(play(init(0), "xd"), 1, "[Pair]").cleared == 2

# Grade line and one-route danger: the clean fast win grades S,
# the dusk loss grades F, and a lone playable card is named.
expect grade(won) == "S" and Str.contains(view(won), "Grade S")
    and Str.contains(view(init(0)), "Grade pace: S clean win by daylight 9")
    and grade(play(init(0), "wwwwwwwwwwww")) == "F"
    and Str.contains(view(play(init(0), "xdxdxdxaaaaxaxa")), "DANGER: only one playable card remains")

# No dead Pin button on a covered slot or beside a non-pairing
# pin, and free hint advice survives the cap and last daylight.
expect !Str.contains(view(play(init(0), "a")), "[Pin]")
    and !Str.contains(view(play(init(0), "xdd")), "[Pin]")
    and !Str.contains(view(play(init(0), "xdd")), "[Pair]")
    and Str.contains(update(play(init(0), "ddhddhddh"), 1, "hint").notice, "already on a playable card")
    and update(play(init(0), "wwwwwwwwwww"), 1, "hint").turn == 11
    and Str.contains(view(play(init(0), "ddhddhddh")), "[Hint]")

# Lap escalation: wrapping past deal 64 tightens daylight to 10
# by lap 3, caps assists at 1, rides the "~L" snapshot suffix,
# and a forged lap suffix is rejected like any illegal journal.
expect {
    wrapped = update({ ..init(63), phase: "cleared", lap: 1 }, 1, "next")
    dark = play(wrapped, "wwwwwwwwww")
    wrapped.seed == 0 and wrapped.lap == 2 and daylight(wrapped) == 10
    and assist_cap(wrapped) == 1 and Str.contains(view(wrapped), "Daylight 0/10")
    and Str.contains(view(wrapped), "Lap 3")
    and dark.phase == "dusk" and dark.turn == 10 and grade(dark) == "F"
    and Str.contains(snapshot(dark), "~2") and restore(snapshot(dark)) == dark
    and update(dark, 1, "reset").lap == 2
    and Str.contains(restore("${snapshot(dark)}~1").notice, "Save rejected")
    and Str.contains(restore("S2AHKxHG~3").notice, "Save rejected")
    and restore("S2AHKxHG~2").lap == 2 and restore("S2AHKxHG~2").cleared == 2
}

# --- Additional edge-case, alias, scoring, and snapshot/restore tests ---

expect face(0) == "--" and suit(0) == "H" and suit(1) == "D" and suit(2) == "C" and suit(3) == "S" and suit(4) == "H"

expect symbol(0) == "A" and symbol(26) == "a" and symbol(52) == "0" and symbol(62) == "-" and symbol(63) == "_"
    and number(Str.to_utf8("Aa0-_?"), 0) == 0
    and number(Str.to_utf8("Aa0-_?"), 1) == 26
    and number(Str.to_utf8("Aa0-_?"), 2) == 52
    and number(Str.to_utf8("Aa0-_?"), 3) == 62
    and number(Str.to_utf8("Aa0-_?"), 4) == 63
    and number(Str.to_utf8("Aa0-_?"), 5) == 64

expect {
    s = shuffle([1, 2, 3, 4, 5], 7)
    shuffle([1, 2, 3, 4, 5], 0) == [1, 2, 3, 4, 5]
    and List.len(s) == 5
    and List.all([1, 2, 3, 4, 5], |v| List.contains(s, v))
}

expect init(64) == init(0) and init(65) == init(1) and init(127) == init(63)

expect update({ ..init(0), pos: 0 }, 1, "a").pos == 9
    and update({ ..init(0), pos: 9 }, 1, "d").pos == 0

expect free(init(0), 6) and free(init(0), 9) and !free(init(0), 0) and !free(init(0), 5)

expect daylight({ ..init(0), lap: 0 }) == 12
    and daylight({ ..init(0), lap: 1 }) == 11
    and daylight({ ..init(0), lap: 2 }) == 10
    and daylight({ ..init(0), lap: 5 }) == 10

expect assist_cap({ ..init(0), lap: 1 }) == 2
    and assist_cap({ ..init(0), lap: 2 }) == 1
    and assist_cap({ ..init(0), lap: 3 }) == 1
    and assist_cap({ ..init(48), lap: 2 }) == 1

expect grade(init(0)) == "-"
    and grade({ ..init(0), phase: "cleared", turn: 10, undos: 0 }) == "A"
    and grade({ ..init(0), phase: "cleared", turn: 9, undos: 1 }) == "A"
    and grade({ ..init(0), phase: "cleared", turn: 12 }) == "B"
    and grade({ ..init(0), phase: "cleared", turn: 14 }) == "C"
    and grade({ ..init(0), phase: "cleared", turn: 15 }) == "D"
    and grade({ ..init(0), phase: "dusk", cleared: 8 }) == "D"
    and grade({ ..init(0), phase: "stranded", cleared: 7 }) == "F"

expect score({ ..init(0), cleared: 0, undos: 2 }) == 0
    and score({ ..init(0), cleared: 1, undos: 2 }) == 0
    and score({ ..init(0), cleared: 2, undos: 1 }) == 10

expect normalize(" [Left] ") == "left"
    and normalize("NEXT\t") == "next"
    and canonical("<") == "a"
    and canonical(">") == "d"
    and canonical("enter") == "x"
    and canonical("space") == "x"
    and canonical("select") == "x"
    and canonical("takeback") == "undo"
    and canonical("restart") == "reset"
    and canonical("retry") == "reset"
    and canonical("newdeal") == "next"
    and canonical("continue") == "next"
    and canonical("bogus") == ""

expect snapshot(update(init(0), 1, "")) == snapshot(init(0))
    and Str.contains(update(init(0), 1, "   ").notice, "Unknown command")

expect position(init(0), 10, 10) == init(0)
    and position(init(0), 6, 0) == init(0)
    and position(won, 6, 10) == won
    and position(init(0), 7, 10).pos == 7

expect wants(init(0)) == "{}" and layout(init(0), 120, 40) == view(init(0))

expect {
    rec = records(won)
    Str.contains(rec, "\"app_id\":\"pyramid-sun\"")
    and Str.contains(rec, "\"score\":130")
    and Str.contains(rec, "\"outcome\":\"cleared\"")
    and Str.contains(rec, "\"grade\":\"S\"")
    and Str.contains(rec, "\"lap\":0")
}

expect {
    m = init(0)
    rot = update(m, 1, "w")
    List.len(rot.reserve) == List.len(m.reserve)
    and List.last(rot.reserve) == List.first(m.reserve)
    and rot.turn == 1
    and restore(snapshot(rot)) == rot
}

expect {
    wrapped0 = update({ ..init(63), phase: "cleared", lap: 0 }, 1, "next")
    wrapped2 = update({ ..init(63), phase: "cleared", lap: 2 }, 1, "next")
    wrapped0.seed == 0 and wrapped0.lap == 1 and wrapped0.phase == "in_progress"
    and wrapped2.seed == 0 and wrapped2.lap == 2
}

expect {
    lap1_dusk = play({ ..init(0), lap: 1 }, "wwwwwwwwwww")
    lap1_dusk.phase == "dusk" and lap1_dusk.turn == 11 and daylight(lap1_dusk) == 11
    and restore(snapshot(lap1_dusk)) == lap1_dusk
}

expect {
    dirty = { ..play(init(0), "xdx"), lap: 1, undos: 1 }
    reset_m = update(dirty, 1, "reset")
    reset_m.lap == 1 and reset_m.turn == 0 and reset_m.cleared == 0 and reset_m.undos == 0 and reset_m.journal == ""
}

expect {
    hinted = play(init(0), "ddh")
    undone = update(hinted, 1, "undo")
    hints_used(hinted) == 1 and hints_used(undone) == 0 and undone.turn == 0 and undone.undos == 1
    and snapshot(restore(snapshot(undone))) == snapshot(undone)
}

expect {
    dry = { ..init(0), reserve: [] }
    Str.contains(view(dry), "Sun -- (wheel empty)") and !Str.contains(view(dry), "[Rotate]")
}

expect {
    covered_z = update(play(init(0), "a"), 1, "z")
    empty_z = update(play(init(0), "xdx"), 1, "z")
    Str.contains(covered_z.notice, "Covered card") and covered_z.turn == 0
    and Str.contains(empty_z.notice, "Empty slot") and empty_z.turn == 1
}

expect {
    m = play(init(0), "xdxdxdxaaaaxaxazaxaxa")
    hint_k = update(m, 1, "hint")
    at(m.cards, m.pos) / 4 == 13
    and Str.contains(hint_k.notice, "king at the cursor") and hint_k.turn == m.turn
}

expect Str.contains(restore("S2AB").notice, "Save rejected")
    and Str.contains(restore("S3AAK").notice, "Save rejected")
    and Str.contains(restore("S2AAK!").notice, "Save rejected")
    and Str.contains(restore("S2AAK~").notice, "Save rejected")
    and Str.contains(restore("S2AAKx").notice, "Save rejected")

expect List.all([0, 5, 16, 32, 48, 63], |seed| {
    m = init(seed)
    List.len(m.cards) == 10 and List.len(m.reserve) == 4 and has_move(m) and restore(snapshot(m)) == m
})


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

# Exact pre-extraction card and reserve order for representative seeds.
expect init(0).cards == [55, 48, 6, 17, 22, 35, 28, 25, 8, 46] and init(0).reserve == [39, 16, 26, 23]
expect init(1).cards == [55, 39, 17, 22, 48, 6, 8, 46, 25, 28] and init(1).reserve == [23, 35, 16, 26]
expect init(17).cards == [55, 39, 17, 22, 35, 48, 25, 46, 8, 28] and init(17).reserve == [16, 6, 23, 26]
expect init(63).cards == [55, 6, 48, 17, 46, 8, 35, 25, 22, 28] and init(63).reserve == [26, 23, 16, 39]
