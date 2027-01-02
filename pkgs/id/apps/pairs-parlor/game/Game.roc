# Pairs Parlor. Solo arcade: you are Rose, the CPU plays Teal with a
# memory of every card you have revealed, so a miss that exposes a
# mate is punished. Match a pair to go again; CPU replies at once.
# Buttons in the view are verbatim lowercase commands that fire in
# that state. Junk/inapplicable input is a loud ERROR with zero game
# change. Hint names a mate's cell, is capped per deal (fewer at
# higher levels), and adds priced debt (capped 9) that survives
# reset/quit/next/restore. Quit forfeits (grade F). Reset/next deal
# an attempt-salted variant, never the identical deal; escaping a
# started deal by reset adds debt. A win escalates the level (fewer
# turns/hints), a loss eases it. Snapshots stay legacy P2 while all
# new fields are default, else P3 (see snapshot/restore below).
import kit.Tape
import cards.Cards
import primitives.Cohort

Model : {
    difficulty : Str,
    seed : U64, pos : U64, choice : U64, journal : Str,
    cards : List(U64), turn : U64, rose : U64, teal : U64,
    player : Str, missed : Bool, phase : Str,
    rose_pts : U64, teal_pts : U64, streak : U64,
    level : U64, attempt : U64, debt : U64, hints : U64,
    forfeited : Bool, msg : U64, msg_arg : U64,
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

cap9 : U64 -> U64
cap9 = |value| if value > 9 { 9 } else { value }

# Level 1..5: each step up closes the salon 3 turns sooner and
# tightens the hint allowance (3/2/1/0/0).
turn_limit : Model -> U64
turn_limit = |m| 39 - 3 * m.level

allowance_for : U64 -> U64
allowance_for = |level|
    if level <= 1 { 3 }
    else if level == 2 { 2 }
    else if level == 3 { 1 }
    else { 0 }

hint_allowance : Model -> U64
hint_allowance = |m| allowance_for(m.level)

# Attempt 0 is the canonical deal for the seed (seed 0 teaches);
# later attempts salt the shuffle so reset/next never replay the
# identical layout. Attempt is bounded to 0..4095 by snapshot
# encoding and wraps only after a full cycle of re-deals.
deal_model : U64, U64, U64, U64 -> Model
deal_model = |seed, attempt, level, debt| {
    variant = if attempt == 0 { seed } else { seed + attempt * 29 + 7 }
    cards = shuffle([5, 15, 34, 48, 15, 9, 48, 22, 22, 5, 34, 9], variant)
    {
        difficulty: "normal",
        seed: seed, pos: 0, choice: 12, journal: "", cards: cards,
        turn: 0, rose: 0, teal: 0, player: "rose", missed: Bool.False, phase: "in_progress",
        rose_pts: 0, teal_pts: 0, streak: 0,
        level: level, attempt: attempt, debt: debt, hints: 0,
        forfeited: Bool.False, msg: 0, msg_arg: 0,
    }
}

init : U64 -> Model
init = |seed| deal_model(seed % 64, 0, 1, 0)

# A pending miss stays face up and locks the cursor until handoff.
# The first flip is already recorded, so loading cannot change it.
position : Model, U64, U64 -> Model
position = |m, pos, choice|
    if m.phase == "in_progress" and !m.missed and pos < 12 and choice == m.choice {
        { ..m, pos: pos }
    } else { m }

finish : Model -> Model
finish = |m|
    if m.rose + m.teal < 6 and m.turn < turn_limit(m) {
        m
    } else {
        phase =
            if m.rose > m.teal or (m.rose == m.teal and m.rose_pts > m.teal_pts) { "rose" }
            else if m.teal > m.rose or (m.rose == m.teal and m.teal_pts > m.rose_pts) { "teal" }
            else { "draw" }
        { ..m, phase: phase }
    }

# CPU flips are not journaled: replaying your journal re-derives
# them deterministically, so snapshots stay canonical.
flip_as : Model, Bool -> Model
flip_as = |m, record| {
    journal = if record { "${m.journal}x${symbol(m.pos)}${symbol(m.choice)}" } else { m.journal }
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
        streak = m.streak + 1
        gain = 100 + 25 * (streak - 1)
        finish({
            ..m, journal: journal, cards: cards, choice: 12, turn: m.turn + 1,
            rose: rose, teal: teal, streak: streak,
            rose_pts: if m.player == "rose" { m.rose_pts + gain } else { m.rose_pts },
            teal_pts: if m.player == "teal" { m.teal_pts + gain } else { m.teal_pts },
        })
    } else {
        finish({ ..m, turn: m.turn + 1, missed: Bool.True, journal: journal, streak: 0 })
    }
}

flip : Model -> Model
flip = |m| flip_as(m, Bool.True)

# Positions you have revealed, decoded from the journal.
seen : Model -> List(U64)
seen = |m|
    List.fold(List.map_with_index(Str.to_utf8(m.journal), |_b, i| i), [], |acc, i|
        if i % 3 == 1 { List.append(acc, number(Str.to_utf8(m.journal), i)) } else { acc })

mate : Model, U64 -> U64
mate = |m, pos|
    List.fold(List.map_with_index(m.cards, |_c, i| i), 12, |found, i|
        if found < 12 {
            found
        } else if i != pos and at(m.cards, i) != 0 and at(m.cards, i) == at(m.cards, pos) {
            i
        } else {
            12
        })

first_down : Model, U64 -> U64
first_down = |m, skip|
    List.fold(List.map_with_index(m.cards, |_c, i| i), 12, |found, i|
        if found < 12 {
            found
        } else if i != skip and at(m.cards, i) != 0 {
            i
        } else {
            12
        })

# CPU (Teal) turn: take a known pair if you revealed one, else
# probe. Matches chain; a miss stays face up for you to hand over.
cpu_turn : Model, U64 -> Model
cpu_turn = |m, fuel|
    if fuel == 0 or m.phase != "in_progress" or m.player != "teal" or m.missed {
        m
    } else {
        known = List.fold(List.map_with_index(m.cards, |_c, i| i), 12, |found, i|
            if found < 12 {
                found
            } else if at(m.cards, i) != 0 and List.contains(seen(m), mate(m, i)) {
                i
            } else {
                12
            })
        first = if known < 12 { known } else { first_down(m, 12) }
        opened = flip_as({ ..m, pos: first }, Bool.False)
        second = if List.contains(seen(m), mate(m, first)) { mate(m, first) } else { first_down(m, first) }
        cpu_turn(flip_as({ ..opened, pos: second }, Bool.False), fuel - 1)
    }

# Command matching is case-insensitive and collapses spacing, so a
# view button label works exactly as typed ("[hint]", "Hint", "hint"
# all fire); a lone space stays the flip alias.
normalize : Str -> Str
normalize = |event|
    if event == " " {
        " "
    } else {
        Str.join_with(
            List.fold(Str.split_on(event, " "), [], |acc, word| if word == "" { acc } else { List.append(acc, word) }),
            " ",
        )
    }

eq_ci : Str, Str -> Bool
eq_ci = |a, b| eq_ci_bytes(Str.to_utf8(a), Str.to_utf8(b))

eq_ci_bytes : List(U8), List(U8) -> Bool
eq_ci_bytes = |a, b|
    match List.get(a, 0) {
        Ok(x) => match List.get(b, 0) {
            Ok(y) => lower_byte(x) == lower_byte(y) and eq_ci_bytes(List.drop_first(a, 1), List.drop_first(b, 1))
            Err(_) => Bool.False
        }
        Err(_) => List.len(b) == 0
    }

lower_byte : U8 -> U8
lower_byte = |byte| if byte >= 65 and byte <= 90 { byte + 32 } else { byte }

is_word : Str, List(Str) -> Bool
is_word = |cmd, words| List.any(words, |word| eq_ci(cmd, word))

# Message codes (snapshot-encoded, see restore): 0 none, 1 junk,
# 2 next too soon, 3 quit after result, 4 hint unavailable, 5 hint
# (msg_arg = mate cell), 6 quit, 7 reset, 8 next, 9 game over,
# 10 flip empty/same, 11 move during review. An ERROR changes only
# the message: board, turn, journal, and counters are untouched and
# the CPU never moves on junk.
error : Model, U64 -> Model
error = |m, code| { ..m, msg: code, msg_arg: 0 }

level_after : Model -> U64
level_after = |m|
    if m.phase == "rose" {
        if m.level >= 5 { 5 } else { m.level + 1 }
    } else if m.phase == "teal" {
        if m.level > 1 { m.level - 1 } else { 1 }
    } else {
        m.level
    }

next_attempt : Model -> U64
next_attempt = |m| (m.attempt + 1) % 4096

# Reset deals a salted variant of the same seed, keeping debt. At a
# result it applies the same level step as next (a win cannot dodge
# escalation); escaping a started deal adds 1 debt.
reset_game : Model -> Model
reset_game = |m| {
    started = m.phase == "in_progress" and (m.turn > 0 or m.choice != 12 or m.journal != "")
    debt = if started { cap9(m.debt + 1) } else { m.debt }
    fresh = deal_model(m.seed, next_attempt(m), level_after(m), debt)
    { ..fresh, msg: 7 }
}

# Next banks the result's level step and deals the next seed as a
# salted variant, keeping debt.
next_game : Model -> Model
next_game = |m| {
    fresh = deal_model((m.seed + 1) % 64, next_attempt(m), level_after(m), m.debt)
    { ..fresh, msg: 8 }
}

# Quit forfeits to Teal at any live moment (including during a miss
# review, on either seat's review): grade F, score 0, debt kept.
quit_game : Model -> Model
quit_game = |m|
    if m.phase != "in_progress" {
        error(m, 3)
    } else {
        { ..m, phase: "teal", forfeited: Bool.True, msg: 6, msg_arg: 0 }
    }

# Hint names only the mate cell of your first pick (or of the card
# under the cursor before picking); it reveals no face. Capped per
# deal, each hint adds 1 debt (capped 9) that reset cannot refund.
give_hint : Model -> Model
give_hint = |m| {
    target = if m.choice != 12 { m.choice } else { m.pos }
    if m.phase != "in_progress" or m.missed or m.player != "rose"
        or m.hints >= hint_allowance(m) or at(m.cards, target) == 0 or mate(m, target) >= 12 {
        error(m, 4)
    } else {
        { ..m, hints: m.hints + 1, debt: cap9(m.debt + 1), msg: 5, msg_arg: mate(m, target) }
    }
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
    cmd = normalize(key)
    if is_word(cmd, ["reset", "[reset]"]) { reset_game(m) }
    else if is_word(cmd, ["next", "[next]"]) {
        if m.phase == "in_progress" { error(m, 2) } else { next_game(m) }
    } else if is_word(cmd, ["quit", "[quit]", "forfeit", "[forfeit]", "resign"]) { quit_game(m) }
    else if is_word(cmd, ["hint", "[hint]"]) { give_hint(m) }
    else if is_word(cmd, ["x", "[x]", "flip", "enter", " "]) {
        if m.phase != "in_progress" { error(m, 9) }
        else if !m.missed and (at(m.cards, m.pos) == 0 or m.choice == m.pos) { error(m, 10) }
        else { cpu_turn(flip({ ..m, msg: 0, msg_arg: 0 }), 12) }
    } else if is_word(cmd, ["a", "[a]", "left"]) {
        if m.phase != "in_progress" { error(m, 9) }
        else if m.missed { error(m, 11) }
        else { { ..m, pos: 4 * (m.pos / 4) + ((m.pos + 3) % 4), msg: 0, msg_arg: 0 } }
    } else if is_word(cmd, ["d", "[d]", "right"]) {
        if m.phase != "in_progress" { error(m, 9) }
        else if m.missed { error(m, 11) }
        else { { ..m, pos: 4 * (m.pos / 4) + ((m.pos + 1) % 4), msg: 0, msg_arg: 0 } }
    } else if is_word(cmd, ["w", "[w]", "up"]) {
        if m.phase != "in_progress" { error(m, 9) }
        else if m.missed { error(m, 11) }
        else { { ..m, pos: (m.pos + 8) % 12, msg: 0, msg_arg: 0 } }
    } else if is_word(cmd, ["s", "[s]", "down"]) {
        if m.phase != "in_progress" { error(m, 9) }
        else if m.missed { error(m, 11) }
        else { { ..m, pos: (m.pos + 4) % 12, msg: 0, msg_arg: 0 } }
    } else {
        error(m, 1)
    }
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

# Score docks 25 per debt point from Rose's raw points; a forfeit
# scores 0. Grade: a loss (or forfeit) is F, a draw C/D by debt, a
# win bands by score and debt; while live it projects from debt.
score_points : Model -> U64
score_points = |m|
    if m.forfeited or m.debt * 25 >= m.rose_pts { 0 } else { m.rose_pts - m.debt * 25 }

grade_label : Model -> Str
grade_label = |m|
    if m.phase == "teal" { "F" }
    else if m.phase == "draw" { if m.debt > 3 { "D" } else { "C" } }
    else if m.phase == "rose" {
        if score_points(m) >= 850 and m.debt == 0 { "S" }
        else if score_points(m) >= 650 and m.debt <= 2 { "A" }
        else if score_points(m) >= 450 and m.debt <= 4 { "B" }
        else if score_points(m) >= 250 { "C" }
        else { "D" }
    } else if m.debt == 0 { "S" }
    else if m.debt == 1 { "A" }
    else if m.debt <= 3 { "B" }
    else if m.debt <= 6 { "C" }
    else { "D" }

msg_text : Model -> Str
msg_text = |m|
    if m.msg == 1 { "ERROR: Not understood - move wasd, flip x, or hint/quit/reset/next." }
    else if m.msg == 2 { "ERROR: Finish this deal first - next banks the result (quit forfeits)." }
    else if m.msg == 3 { "ERROR: Game is over - next or reset deals again." }
    else if m.msg == 4 { "ERROR: Hint unavailable now (used up, review, or no face-down card picked)." }
    else if m.msg == 5 { "Hint: its mate is at row ${(m.msg_arg / 4 + 1).to_str()}, column ${(m.msg_arg % 4 + 1).to_str()} (debt ${m.debt.to_str()}/9)." }
    else if m.msg == 6 { "Quit: Rose forfeits - Teal wins, grade F." }
    else if m.msg == 7 { "Reset: fresh variant deal, debt kept." }
    else if m.msg == 8 { "Next deal: level ${m.level.to_str()}, debt kept." }
    else if m.msg == 9 { "ERROR: Game is over - next or reset deals again." }
    else if m.msg == 10 { "ERROR: That space is empty or already picked - move to a face-down card." }
    else if m.msg == 11 { "ERROR: Reviewing a miss - x hands over before moving." }
    else if m.phase == "draw" { "Draw!" }
    else if m.phase != "in_progress" { "${m.phase} wins the parlor!" }
    else if m.missed { "Miss! Press x to hand over" }
    else if m.choice == 12 { "${m.player} picks first" }
    else { "${m.player} picks second" }

danger_line : Model -> Str
danger_line = |m| {
    turns_left = turn_limit(m) - m.turn
    if m.phase != "in_progress" { "DANGER: none (game over)" }
    else if m.teal > m.rose and 6 - m.teal <= m.teal { "DANGER: Teal cannot be caught on pairs - only points can save Rose" }
    else if turns_left <= 6 { "DANGER: salon closing in ${turns_left.to_str()} turns; Teal remembers every revealed mate" }
    else if m.missed and m.player == "rose" { "DANGER: your miss exposed two faces; Teal remembers their mates" }
    else { "DANGER: Teal remembers every card you reveal and punishes exposed mates" }
}

# State-aware verbatim buttons: every label is a lowercase command
# that fires in this state (flip/hint omitted when they would only
# error, movement omitted during review, quit omitted at a result).
buttons_line : Model -> Str
buttons_line = |m|
    if m.phase != "in_progress" {
        "Buttons: [next] [reset]"
    } else if m.missed {
        "Buttons: [x] [quit] [reset]"
    } else {
        flip_btn = if at(m.cards, m.pos) == 0 or m.choice == m.pos { "" } else { " [x]" }
        hint_btn = if m.hints < hint_allowance(m) and (m.choice != 12 or at(m.cards, m.pos) != 0) { " [hint]" } else { "" }
        "Buttons: [w] [a] [s] [d]${flip_btn}${hint_btn} [quit] [reset]"
    }

view : Model -> Str
view = |m| {
    title = "PAIRS PARLOR   Rose ${m.rose.to_str()} (${m.rose_pts.to_str()} pts)  Teal CPU ${m.teal.to_str()} (${m.teal_pts.to_str()} pts)"
    pairs_left = 6 - m.rose - m.teal
    turns_left = turn_limit(m) - m.turn
    table = "${row(m, 0)}\n${row(m, 1)}\n${row(m, 2)}"
    warn = if m.phase == "in_progress" and turns_left <= 6 { "  Salon closing: ${turns_left.to_str()} turns left!" } else { "" }
    streak = if m.streak >= 2 { "  Streak x${m.streak.to_str()} (+${(100 + 25 * m.streak).to_str()} next pair)" } else { "" }
    grade_line =
        if m.phase == "in_progress" {
            "GRADE: projected ${grade_label(m)} (debt ${m.debt.to_str()}/9, hints ${m.hints.to_str()}/${hint_allowance(m).to_str()})"
        } else {
            "GRADE: ${grade_label(m)} (debt ${m.debt.to_str()}/9, hints ${m.hints.to_str()}/${hint_allowance(m).to_str()})"
        }
    "${title}\nGOAL: claim more pairs than Teal CPU in ${turn_limit(m).to_str()} turns; points break a pairs tie. Match a pair to go again.\n${table}\n${msg_text(m)}   Pairs left ${pairs_left.to_str()}  Turn ${m.turn.to_str()}/${turn_limit(m).to_str()}${warn}${streak}\nSCORE: ${score_points(m).to_str()} pts (Rose ${m.rose_pts.to_str()} raw - ${(m.debt * 25).to_str()} debt, Teal ${m.teal_pts.to_str()})  Level ${m.level.to_str()}  Attempt ${m.attempt.to_str()}\n${grade_line}\n${danger_line(m)}\n${buttons_line(m)}\nMove wasd/arrows, flip/hand over x/enter; hint names a mate cell and adds debt."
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
id_raw_records = |m| {
    grade_json = if m.phase == "in_progress" { "" } else { grade_label(m) }
    forfeited_json = if m.forfeited { "true" } else { "false" }
    "{\"turn\":${m.turn.to_str()},\"rose\":${m.rose.to_str()},\"teal\":${m.teal.to_str()},\"rose_pts\":${m.rose_pts.to_str()},\"teal_pts\":${m.teal_pts.to_str()},\"level\":${m.level.to_str()},\"attempt\":${m.attempt.to_str()},\"debt\":${m.debt.to_str()},\"hints\":${m.hints.to_str()},\"forfeited\":${forfeited_json},\"score\":${score_points(m).to_str()},\"grade\":\"${grade_json}\",\"app_result\":{\"app_id\":\"pairs-parlor\",\"result_kind\":\"match\",\"players\":[\"rose\",\"teal\"],\"outcome\":\"${m.phase}\",\"summary\":\"Rose ${m.rose.to_str()}, Teal ${m.teal.to_str()}\"}}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

# Legacy P2: version, one byte each for deal, cursor and choice,
# then journal entries (legal input + pre-action selection). It is
# still emitted byte-identically whenever every newer field is at
# its default (level 1, attempt/debt/hints 0, no forfeit/message),
# so old saves load and fresh snapshots are unchanged. P3 adds, in
# order, level, attempt (two base-64 symbols), debt, hints, forfeit
# flag, message code and message arg before the same journal.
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
id_raw_snapshot = |m|
    if m.level == 1 and m.attempt == 0 and m.debt == 0 and m.hints == 0 and !m.forfeited and m.msg == 0 {
        "P2${symbol(m.seed)}${symbol(m.pos)}${symbol(m.choice)}${m.journal}"
    } else {
        forfeit_digit = if m.forfeited { 1 } else { 0 }
        "P3${symbol(m.seed)}${symbol(m.pos)}${symbol(m.choice)}${symbol(m.level)}${symbol(m.attempt / 64)}${symbol(m.attempt % 64)}${symbol(m.debt)}${symbol(m.hints)}${symbol(forfeit_digit)}${symbol(m.msg)}${symbol(m.msg_arg)}${m.journal}"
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
    if n >= 2 and char_at(bytes, 1) == "3" {
        restore_p3(text, bytes, n)
    } else if n < 5 or n > 329 or n % 3 != 2 {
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

# P3 header values are bounds-checked before any arithmetic on
# them (a forged level/attempt/debt can never overflow or mint
# free hints: debt must cover hints spent, hints must fit the
# level allowance, a forfeit only stands on a live replay). The
# journal then replays exactly as P2 and the canonical snapshot
# must reproduce the input byte for byte.
restore_p3 : Str, List(U8), U64 -> Model
restore_p3 = |text, bytes, n| {
    seed = number(bytes, 2)
    pos = number(bytes, 3)
    choice = number(bytes, 4)
    level = number(bytes, 5)
    attempt_hi = number(bytes, 6)
    attempt_lo = number(bytes, 7)
    debt = number(bytes, 8)
    hints = number(bytes, 9)
    forfeit_digit = number(bytes, 10)
    msg = number(bytes, 11)
    msg_arg = number(bytes, 12)
    header_ok = n >= 13 and n <= 337 and n % 3 == 1
        and seed < 64 and pos < 12 and choice <= 12
        and level >= 1 and level <= 5 and attempt_hi < 64 and attempt_lo < 64
        and debt <= 9 and hints <= 3 and hints <= allowance_for(level) and debt >= hints
        and forfeit_digit <= 1 and msg <= 11 and msg_arg < 12
        and (msg == 5 or msg_arg == 0) and (msg != 5 or hints > 0)
        and (forfeit_digit == 0 or msg == 6 or msg == 1 or msg == 3 or msg == 4 or msg == 9)
    if !header_ok {
        init(0)
    } else {
        base = { ..deal_model(seed, attempt_hi * 64 + attempt_lo, level, debt), hints: hints }
        steps = List.map_with_index(bytes, |_b, i| i)
        replay = List.fold(steps, base, |m, i|
            if i >= 13 and (i - 13) % 3 == 0 {
                prior = position(m, number(bytes, i + 1), number(bytes, i + 2))
                update(prior, 1, char_at(bytes, i))
            } else {
                m
            }
        )
        candidate = position(replay, pos, choice)
        forfeited_model =
            if forfeit_digit == 1 {
                { ..candidate, phase: "teal", forfeited: Bool.True }
            } else {
                candidate
            }
        restored = { ..forfeited_model, msg: msg, msg_arg: msg_arg }
        if (forfeit_digit == 0 or candidate.phase == "in_progress") and snapshot(restored) == text {
            restored
        } else {
            init(0)
        }
    }
}


play : Model, Str -> Model
play = |start, tape| Tape.play(start, tape, |m, key| update(m, 1, key))

# Junk is a loud ERROR with zero game change, and restores as such.
expect {
    junked = update(init(5), 1, "?")
    junked.msg == 1 and junked.turn == 0 and junked.pos == 0 and junked.journal == ""
        and junked.cards == init(5).cards and Str.contains(view(junked), "ERROR")
        and restore(snapshot(junked)) == junked
}
# Reset deals a salted variant (attempt 1), never the identical deal.
expect {
    reset = update(init(39), 1, "reset")
    reset.seed == 39 and reset.attempt == 1 and reset.turn == 0 and reset.msg == 7
        and restore(snapshot(reset)) == reset and restore("wrong") == init(0)
}
expect restore("P2???") == init(0) and restore("P2ABA?xx?") == init(0)
expect List.all([0, 1, 13, 31, 63], |seed| {
    mid = play(init(seed), "dxwda")
    restore(snapshot(mid)) == mid
})
# Fresh/default snapshots stay byte-identical legacy P2.
expect snapshot(init(0)) == "P2AAM" and Str.starts_with(snapshot(won), "P2")
expect won.phase == "rose" and restore(snapshot(won)) == won
expect {
    after = play(won, "awdxxz")
    after.phase == "rose" and after.turn == 6 and after.rose == 6 and after.msg == 1
}
expect {
    reset = update(won, 1, "reset")
    reset.level == 2 and reset.attempt == 1 and reset.seed == 0 and reset.debt == 0
}
expect restore("${snapshot(won)}xAA") == init(0)

won = play(init(0), "xdssxwwxsaxddwxssxwwdxsaxaxddsxwxdsx")
expect won.turn == 6 and won.rose == 6 and won.teal == 0
expect won.rose_pts == 975 and won.streak == 6
expect score_points(won) == 975 and grade_label(won) == "S"
    and Str.contains(view(won), "SCORE: 975") and Str.contains(view(won), "GRADE: S")
# Win escalates on next; next mid-deal is an ERROR changing nothing.
expect {
    next = update(won, 1, "next")
    next.level == 2 and next.seed == 1 and next.attempt == 1 and next.turn == 0
        and hint_allowance(next) == 2 and turn_limit(next) == 33
}
expect {
    early = update(init(0), 1, "next")
    early.msg == 2 and early.turn == 0 and early.pos == 0 and early.cards == init(0).cards
}
expect {
    taped = play(init(0), "right")
    taped.msg == 1 and taped.pos == 0 and taped.turn == 0
        and update(init(0), 1, "right").pos == 1 and update(init(0), 1, "[d]").pos == 1
        and update(init(0), 1, "D").pos == 1
}
expect update(init(0), 1, "enter") == update(init(0), 1, "x")
    and update(init(0), 1, " ") == update(init(0), 1, "x")
# Buttons are verbatim lowercase commands, state-aware, and fire.
expect Str.contains(view(init(0)), "Buttons: [w] [a] [s] [d] [x] [hint] [quit] [reset]")
    and Str.contains(view(won), "Buttons: [next] [reset]")
    and !Str.contains(view(won), "[quit]")
    and update(init(0), 1, "[w]").pos == 8 and update(won, 1, "[next]").level == 2
expect Str.contains(view(init(0)), "GOAL:") and Str.contains(view(init(0)), "DANGER:")
    and Str.contains(view(init(0)), "SCORE:") and Str.contains(view(init(0)), "GRADE: projected S")
# Flipping the picked or an empty space errors without a turn spent.
expect {
    same = play(init(0), "xx")
    taken = play(init(0), "xdssx")
    empty = update(taken, 1, "x")
    same.msg == 10 and same.choice == 0 and same.turn == 0
        and taken.rose == 1 and taken.pos == 9 and empty.msg == 10 and empty.turn == 1
}
expect {
    miss = play(init(0), "xdx")
    moved = play(miss, "wasd")
    quit = update(miss, 1, "quit")
    miss.missed and miss.turn == 1 and restore(snapshot(miss)) == miss
        and moved.msg == 11 and moved.pos == miss.pos and moved.turn == 1 and moved.missed
        and Str.contains(view(miss), "Buttons: [x] [quit] [reset]")
        and quit.phase == "teal" and quit.forfeited
}
expect {
    # Rose misses exposing 0 and 1; the CPU remembers both mates,
    # banks two pairs, then probes and misses face-up. Junk and hint
    # during that review change nothing and never trigger the CPU.
    teal = play(init(0), "xdxx")
    junked = update(teal, 1, "?")
    hinted = update(teal, 1, "hint")
    teal.teal == 2 and teal.rose == 0 and teal.player == "teal"
        and teal.turn == 4 and teal.missed and restore(snapshot(teal)) == teal
        and junked.msg == 1 and junked.teal == 2 and junked.turn == 4 and junked.missed
        and hinted.msg == 4 and hinted.hints == 0 and hinted.debt == 0
}
expect {
    last = init(0)
    drawn = play({ ..last, turn: 35 }, "xdx")
    drawn.phase == "draw" and grade_label(drawn) == "C"
}
expect !Str.contains(view(init(0)), "AD  ") and Str.contains(view(play(init(0), "x")), "AD  ")
# Hint names only the mate cell (no face leak), is priced, and the
# debt survives reset, quit, next, and restore.
expect {
    hinted = update(init(0), 1, "hint")
    reset = update(hinted, 1, "reset")
    quit = update(hinted, 1, "quit")
    next = update(quit, 1, "next")
    hinted.hints == 1 and hinted.debt == 1 and hinted.msg == 5 and hinted.msg_arg == 9
        and Str.contains(view(hinted), "row 3, column 2") and !Str.contains(view(hinted), "AD  ")
        and restore(snapshot(hinted)) == hinted
        and reset.debt == 1 and reset.hints == 0 and reset.attempt == 1
        and quit.phase == "teal" and quit.forfeited and quit.debt == 1
        and grade_label(quit) == "F" and score_points(quit) == 0
        and next.level == 1 and next.seed == 1 and next.attempt == 1 and next.debt == 1
}
# Hints cap at the level allowance; asking past it errors for free.
expect {
    capped = update(update(update(init(0), 1, "hint"), 1, "hint"), 1, "hint")
    refused = update(capped, 1, "hint")
    capped.hints == 3 and capped.debt == 3
        and refused.msg == 4 and refused.hints == 3 and refused.debt == 3
}
# Escaping a started deal by reset adds debt on top of the variant.
expect {
    escaped = update(play(init(0), "xdx"), 1, "reset")
    escaped.debt == 1 and escaped.attempt == 1 and escaped.turn == 0 and escaped.journal == ""
        and restore(snapshot(escaped)) == escaped
}
# Quit forfeits at grade F; quitting a finished game errors.
expect {
    quit = update(init(0), 1, "[quit]")
    again = update(quit, 1, "quit")
    quit.phase == "teal" and quit.forfeited and grade_label(quit) == "F"
        and Str.contains(view(quit), "GRADE: F")
        and Str.contains(view(quit), "Buttons: [next] [reset]")
        and again.msg == 3 and again.phase == "teal"
}
# Natural loss to completion: Rose keeps exposing mates, Teal banks
# all six pairs. Grade F, and next eases (level floor 1 here).
expect {
    lost = play(init(0), "xdxxxsxddxxxwxax")
    next = update(lost, 1, "next")
    lost.phase == "teal" and lost.rose == 0 and lost.teal == 6 and lost.turn == 9
        and grade_label(lost) == "F" and score_points(lost) == 0
        and restore(snapshot(lost)) == lost
        and next.level == 1 and next.seed == 1 and next.attempt == 1
}
# A loss at level 2 eases back to level 1 on next.
expect {
    level2 = update(won, 1, "next")
    quit = update(level2, 1, "quit")
    eased = update(quit, 1, "next")
    level2.level == 2 and quit.phase == "teal" and grade_label(quit) == "F"
        and eased.level == 1 and eased.seed == 2 and eased.attempt == 2
}
# Legacy P2 snapshots restore exactly; forged P3 headers (debt 10,
# level 0, hints exceeding debt) are rejected before arithmetic.
expect restore("P2AAM") == init(0) and restore("P2AAAxAM") == play(init(0), "x")
expect restore("P3AAMBAAKAAAA") == init(0) and restore("P3AAMAAAAAAAA") == init(0)
    and restore("P3AAMBAAABAAA") == init(0)

# --- Additional edge-case, alias, scoring, and snapshot/restore tests ---

expect face(0) == "--" and suit(0) == "H" and suit(1) == "D" and suit(2) == "C" and suit(3) == "S" and suit(4) == "H"

expect symbol(0) == "A" and symbol(26) == "a" and symbol(52) == "0" and symbol(62) == "-" and symbol(63) == "_"
    and number(Str.to_utf8("Aa0-_?"), 0) == 0
    and number(Str.to_utf8("Aa0-_?"), 1) == 26
    and number(Str.to_utf8("Aa0-_?"), 2) == 52
    and number(Str.to_utf8("Aa0-_?"), 3) == 62
    and number(Str.to_utf8("Aa0-_?"), 4) == 63
    and number(Str.to_utf8("Aa0-_?"), 5) == 64

expect cap9(0) == 0 and cap9(9) == 9 and cap9(10) == 9 and cap9(99) == 9

expect {
    s = shuffle([1, 2, 3, 4, 5, 6], 11)
    shuffle([1, 2, 3, 4, 5, 6], 0) == [1, 2, 3, 4, 5, 6]
    and List.len(s) == 6
    and List.all([1, 2, 3, 4, 5, 6], |v| List.contains(s, v))
}

expect init(64) == init(0) and init(65) == init(1) and init(127) == init(63)

expect turn_limit({ ..init(0), level: 1 }) == 36
    and turn_limit({ ..init(0), level: 2 }) == 33
    and turn_limit({ ..init(0), level: 3 }) == 30
    and turn_limit({ ..init(0), level: 4 }) == 27
    and turn_limit({ ..init(0), level: 5 }) == 24

expect allowance_for(0) == 3 and allowance_for(1) == 3 and allowance_for(2) == 2
    and allowance_for(3) == 1 and allowance_for(4) == 0 and allowance_for(5) == 0

expect grade_label({ ..init(0), debt: 0 }) == "S"
    and grade_label({ ..init(0), debt: 1 }) == "A"
    and grade_label({ ..init(0), debt: 2 }) == "B"
    and grade_label({ ..init(0), debt: 3 }) == "B"
    and grade_label({ ..init(0), debt: 4 }) == "C"
    and grade_label({ ..init(0), debt: 6 }) == "C"
    and grade_label({ ..init(0), debt: 7 }) == "D"

expect grade_label({ ..init(0), phase: "rose", rose_pts: 850, debt: 0 }) == "S"
    and grade_label({ ..init(0), phase: "rose", rose_pts: 700, debt: 2 }) == "A"
    and grade_label({ ..init(0), phase: "rose", rose_pts: 550, debt: 4 }) == "B"
    and grade_label({ ..init(0), phase: "rose", rose_pts: 300, debt: 0 }) == "C"
    and grade_label({ ..init(0), phase: "rose", rose_pts: 200, debt: 0 }) == "D"
    and grade_label({ ..init(0), phase: "draw", debt: 3 }) == "C"
    and grade_label({ ..init(0), phase: "draw", debt: 4 }) == "D"
    and grade_label({ ..init(0), phase: "teal", rose_pts: 900 }) == "F"

expect score_points({ ..init(0), rose_pts: 100, debt: 2 }) == 50
    and score_points({ ..init(0), rose_pts: 50, debt: 2 }) == 0
    and score_points({ ..init(0), rose_pts: 500, debt: 0, forfeited: Bool.True }) == 0

expect update(init(0), 1, "a").pos == 3
    and update(init(0), 1, "w").pos == 8
    and update(init(0), 1, "s").pos == 4
    and update(update(init(0), 1, "a"), 1, "d").pos == 0

expect eq_ci("HINT", "hint") and eq_ci("[Reset]", "[reset]") and !eq_ci("hin", "hint")
    and normalize("  [Hint]  ") == "[Hint]"
    and normalize(" ") == " "

expect update(init(0), 1, "left") == update(init(0), 1, "a")
    and update(init(0), 1, "up") == update(init(0), 1, "w")
    and update(init(0), 1, "down") == update(init(0), 1, "s")
    and update(init(0), 1, "flip") == update(init(0), 1, "x")
    and update(init(0), 1, "forfeit") == update(init(0), 1, "quit")
    and update(init(0), 1, "resign") == update(init(0), 1, "quit")

expect {
    r = reset_game(init(0))
    r.debt == 0 and r.attempt == 1 and r.msg == 7 and r.cards != init(0).cards
}

expect {
    l5_win = { ..won, level: 5 }
    next_win = update(l5_win, 1, "next")
    next_win.level == 5 and next_win.seed == 1
}

expect {
    drawn = { ..init(0), phase: "draw", level: 3 }
    next_draw = update(drawn, 1, "next")
    next_draw.level == 3 and next_draw.seed == 1
}

expect wants(init(0)) == "{}" and layout(init(0), 100, 30) == view(init(0))

expect {
    rec = records(won)
    Str.contains(rec, "\"app_id\":\"pairs-parlor\"")
    and Str.contains(rec, "\"score\":975")
    and Str.contains(rec, "\"grade\":\"S\"")
    and Str.contains(rec, "\"outcome\":\"rose\"")
    and Str.contains(rec, "\"forfeited\":false")
}

expect {
    m = init(0)
    mate_of_0 = mate(m, 0)
    mate_of_0 == 9 and at(m.cards, 0) == at(m.cards, mate_of_0)
}

expect restore("P3AAM") == init(0)
    and restore("P2") == init(0)
    and restore("P3AAMBAAABAAx") == init(0)
    and restore("P3AAMFAAKAAAA") == init(0)

expect List.all([0, 4, 12, 27, 45, 63], |seed| {
    m = init(seed)
    List.len(m.cards) == 12 and m.phase == "in_progress" and restore(snapshot(m)) == m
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

# Exact pre-extraction board orders, including repeated card values.
expect init(0).cards == [5, 15, 34, 48, 15, 9, 48, 22, 22, 5, 34, 9]
expect init(1).cards == [48, 15, 48, 22, 9, 5, 34, 22, 9, 15, 5, 34]
expect init(17).cards == [34, 48, 34, 22, 5, 22, 5, 9, 15, 15, 9, 48]
expect init(63).cards == [34, 15, 22, 9, 5, 48, 48, 34, 5, 9, 22, 15]
expect deal_model(63, 4095, 1, 0).cards == [9, 34, 48, 5, 22, 15, 15, 22, 48, 34, 9, 5]
