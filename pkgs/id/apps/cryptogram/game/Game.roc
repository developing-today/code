import lib.RocText
import lib.RocJson
import rng.Rng
import primitives.Cohort

# Cryptogram: a quote enciphered with a seeded monoalphabetic substitution in
# which no letter stands for itself. The player reads each cipher letter as a
# plain letter; the game is won when every cipher letter in the quote is read
# correctly. Letters are ASCII bytes; the key and the quote never leave the
# model except through the decoded text the player has already guessed.

Quote : { text : Str, author : Str }

Command : [Reset, New, Next, GiveUp, Help, Hint, Undo, Map(U8, U8), Clear(U8), Invalid(Str)]

Model : {
    seed : U64,
    quote : U64,
    key : List(U8),
    guesses : List(U8),
    hints : U64,
    history : List(Str),
    won : Bool,
    lost : Bool,
    level : U64,
    moves : U64,
    notice : Str,
    difficulty : Str,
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
    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = { init: init, update: |m, line| update(m, 0, line), view: view }
}

## Short public-domain quotes and proverbs. The deal picks `seed % count`.
quotes : List(Quote)
quotes = [
    { text: "KNOWLEDGE IS POWER.", author: "Francis Bacon" },
    { text: "WELL BEGUN IS HALF DONE.", author: "Aristotle" },
    { text: "BREVITY IS THE SOUL OF WIT.", author: "William Shakespeare" },
    { text: "ALL THAT GLITTERS IS NOT GOLD.", author: "William Shakespeare" },
    { text: "THE PEN IS MIGHTIER THAN THE SWORD.", author: "Edward Bulwer-Lytton" },
    { text: "FORTUNE FAVORS THE BOLD.", author: "Latin proverb" },
    { text: "A JOURNEY OF A THOUSAND MILES BEGINS WITH A SINGLE STEP.", author: "Laozi" },
    { text: "WHERE THERE IS A WILL, THERE IS A WAY.", author: "English proverb" },
    { text: "HOPE IS THE THING WITH FEATHERS.", author: "Emily Dickinson" },
    { text: "NO MAN EVER STEPS IN THE SAME RIVER TWICE.", author: "Heraclitus" },
    { text: "THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG.", author: "Typing pangram" },
    { text: "I THINK, THEREFORE I AM.", author: "Rene Descartes" },
]

hint_cap : U64
hint_cap = 3

hint_cost : U64
hint_cost = 75

help_line : Str
help_line = "Type X=Y to read cipher X as Y, X=. to clear it. Hints: max 3, 75 pts each (debt kept on undo/reset/new)."

## Move budget shrinks as the level rises; wasting moves loses the round.
budget : Model -> U64
budget = |model| {
    total = List.len(cipher_letters(model))
    shrink = if model.level <= 1 { 0 } else if model.level > 5 { 8 } else { (model.level - 1) * 2 }
    total * 2 + 10 - shrink
}

moves_left : Model -> U64
moves_left = |model| if budget(model) > model.moves { budget(model) - model.moves } else { 0 }

finished : Model -> Bool
finished = |model| model.won or model.lost

grade : Model -> Str
grade = |model|
    if model.lost {
        "F"
    } else if model.hints == 0 and model.moves <= List.len(cipher_letters(model)) + 2 {
        "S"
    } else if model.hints <= 1 {
        "A"
    } else if model.hints == 2 {
        "B"
    } else {
        "C"
    }

init : U64 -> Model
init = |seed| deal(seed)

deal : U64 -> Model
deal = |seed| deal_at(seed, 1, 0)

## `hints` (and its debt/cap) carries across reset/retry/new so it can
## never be refunded; only `next` after a finish starts a clean, harder round.
deal_at : U64, U64, U64 -> Model
deal_at = |seed, level, hints| {
    key = make_key(seed)
    {
        seed: seed,
        quote: seed % List.len(quotes),
        key: key,
        guesses: List.repeat(0, 26),
        hints: hints,
        history: [],
        won: Bool.False,
        lost: Bool.False,
        level: level,
        moves: 0,
        notice: "",
        difficulty: "normal",
    }
}

next_seed : U64 -> U64
next_seed = |seed| if seed == 18446744073709551615 { 0 } else { seed + 1 }

noted : Model, Str -> Model
noted = |model, text| { ..model, notice: text }

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |model, _player, raw| match parse_command(raw) {
    Reset => deal_at(model.seed, model.level, model.hints)
    New => deal_at(next_seed(model.seed), model.level, model.hints)
    Next =>
        if finished(model) {
            deal_at(next_seed(model.seed), model.level + 1, 0)
        } else {
            noted(model, "Finish this round first (solve it or give up), then next starts a harder one.")
        }
    GiveUp =>
        if finished(model) {
            noted(model, "This round is already over; use next or reset.")
        } else {
            { ..model, lost: Bool.True, notice: "" }
        }
    Help => noted(model, help_line)
    Hint => hint(model)
    Undo => undo(model)
    Map(c, p) => map_letter(model, c, p)
    Clear(c) => clear_letter(model, c)
    Invalid(reason) => noted(model, reason)
}

## Canonicalised first (trim, collapse spaces, upper-case, aliases), so
## tape/snapshot only ever see canonical history. Extra words are an
## explanatory Invalid, never a silent partial command (`reset junk`
## does not reset).
parse_command : Str -> Command
parse_command = |raw| {
    if Str.count_utf8_bytes(raw) > 64 {
        Invalid("Too long: commands are at most 64 bytes; nothing changed.")
    } else {
        text = upper_ascii(Str.trim(raw))
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        joined = Str.join_with(args, " ")
        head = List.get(args, 0) ?? ""
        if joined == "RESET" or joined == "RETRY" {
            Reset
        } else if joined == "NEW" {
            New
        } else if joined == "NEXT" {
            Next
        } else if joined == "GIVE UP" or joined == "GIVEUP" or joined == "QUIT" {
            GiveUp
        } else if joined == "HELP" or joined == "?" {
            Help
        } else if joined == "HINT" or joined == "H" {
            Hint
        } else if joined == "UNDO" or joined == "U" {
            Undo
        } else if List.len(args) == 1 and Str.count_utf8_bytes(joined) == 3 and RocText.byte_at(Str.to_utf8(joined), 1) == 61 {
            pair_command(RocText.byte_at(Str.to_utf8(joined), 0), RocText.byte_at(Str.to_utf8(joined), 2))
        } else if head == "MAP" and List.len(args) == 3 {
            pair_command(single(args, 1), single(args, 2))
        } else if head == "CLEAR" and List.len(args) == 2 {
            pair_command(single(args, 1), 46)
        } else if List.len(args) == 3 and List.get(args, 1) == Ok("=") {
            pair_command(single(args, 0), single(args, 2))
        } else if List.len(args) == 2 and single(args, 0) != 0 and single(args, 1) != 0 {
            pair_command(single(args, 0), single(args, 1))
        } else if List.contains(["RESET", "RETRY", "NEW", "NEXT", "HINT", "UNDO", "HELP", "GIVE", "MAP", "CLEAR"], head) {
            Invalid("Not understood: \"${joined}\" has extra or missing words; nothing changed. Type help.")
        } else {
            Invalid("Not understood: \"${joined}\". Type X=Y, hint, undo, new, reset, give up, or help; nothing changed.")
        }
    }
}

single : List(Str), U64 -> U8
single = |args, index| {
    bytes = Str.to_utf8(List.get(args, index) ?? "")
    if List.len(bytes) == 1 { RocText.byte_at(bytes, 0) } else { 0 }
}

pair_command : U8, U8 -> Command
pair_command = |c, p|
    if !is_upper(c) {
        Invalid("The cipher letter must be a single letter A-Z; nothing changed.")
    } else if is_upper(p) {
        Map(c, p)
    } else if p == 46 {
        Clear(c)
    } else {
        Invalid("Read a cipher letter as a single letter A-Z, or X=. to clear; nothing changed.")
    }

## A plain letter may not stand for itself, and a no-op guess is rejected.
map_letter : Model, U8, U8 -> Model
map_letter = |model, c, p|
    if finished(model) {
        noted(model, "This round is over; use next for a harder puzzle or reset to retry.")
    } else if !List.contains(cipher_letters(model), c) {
        noted(model, "Cipher ${letter_str(c)} does not appear in this quote; nothing changed.")
    } else if c == p {
        noted(model, "No letter stands for itself, so ${letter_str(c)} cannot be read as ${letter_str(p)}.")
    } else if guess_for(model, c) == p {
        noted(model, "${letter_str(c)} is already read as ${letter_str(p)}; no move spent.")
    } else {
        finish({ ..model,
            guesses: set_byte(model.guesses, letter_index(c), p),
            history: List.append(model.history, "map ${letter_str(c)} ${letter_str(p)}"),
            moves: model.moves + 1,
            notice: "",
        })
    }

clear_letter : Model, U8 -> Model
clear_letter = |model, c|
    if finished(model) {
        noted(model, "This round is over; use next for a harder puzzle or reset to retry.")
    } else if guess_for(model, c) == 0 {
        noted(model, "${letter_str(c)} is not read as anything yet; no move spent.")
    } else {
        finish({ ..model,
            guesses: set_byte(model.guesses, letter_index(c), 0),
            history: List.append(model.history, "clear ${letter_str(c)}"),
            moves: model.moves + 1,
            notice: "",
        })
    }

## Reveal the first cipher letter, in reading order, that is not yet read
## correctly. Any other cipher letter read as that plain letter is cleared.
hint : Model -> Model
hint = |model| {
    if finished(model) {
        noted(model, "This round is over; use next for a harder puzzle or reset to retry.")
    } else if model.hints >= hint_cap {
        noted(model, "Hint cap reached (${hint_cap.to_str()} per setup, debt kept on undo/reset/new); solve the rest yourself.")
    } else {
        match List.find_first(cipher_letters(model), |c| guess_for(model, c) != plain_for(model, c)) {
            Ok(c) => {
                p = plain_for(model, c)
                cleared = List.map(model.guesses, |g| if g == p { 0 } else { g })
                finish({ ..model,
                    guesses: set_byte(cleared, letter_index(c), p),
                    hints: model.hints + 1,
                    history: List.append(model.history, "hint"),
                    moves: model.moves + 1,
                    notice: "",
                })
            }
            Err(_) => noted(model, "Every letter is already read correctly.")
        }
    }
}

## Undo replays the accepted history minus its last move. It costs a move
## and never refunds hint cap/debt, so it cannot farm hints or budget.
undo : Model -> Model
undo = |model|
    if finished(model) {
        noted(model, "This round is over; undo cannot reopen it. Use next or reset.")
    } else if List.is_empty(model.history) {
        noted(model, "Nothing to undo yet.")
    } else {
        replayed = List.fold(List.drop_last(model.history, 1), deal_at(model.seed, model.level, 0), |m, step|
            { ..update(m, 0, step), moves: 0, lost: Bool.False, notice: "" })
        finish({ ..replayed, hints: model.hints, moves: model.moves + 1, notice: "" })
    }

correct_count : Model -> U64
correct_count = |model| List.count_if(cipher_letters(model), |c| guess_for(model, c) == plain_for(model, c))

## Final score (signed: hint debt can take it below zero). It is only
## shown once finished; a live right-count/score would be a per-letter
## oracle for brute-forcing the key.
points : Model -> I64
points = |model| {
    earned = correct_count(model) * 50 + if model.won { 500 } else { 0 }
    costs = model.hints * hint_cost + List.len(conflicts(model)) * 20
    earned.to_i64_wrap() - costs.to_i64_wrap()
}

## Mid-round public score is just the known hint debt, revealing nothing.
public_points : Model -> I64
public_points = |model| if finished(model) { points(model) } else { 0 - (model.hints * hint_cost).to_i64_wrap() }

finish : Model -> Model
finish = |model| {
    won = solved(model)
    { ..model, won: won, lost: !won and model.moves >= budget(model) }
}

solved : Model -> Bool
solved = |model| List.all(cipher_letters(model), |c| guess_for(model, c) == plain_for(model, c))

# --- key and text ------------------------------------------------------------

alphabet_indexes : List(U8)
alphabet_indexes = List.map_with_index(List.repeat(0, 26), |_zero, i| i.to_u8_wrap())

shuffle_steps : List(U64)
shuffle_steps = List.map_with_index(List.repeat(0, 25), |_zero, i| 25 - i)

## key[plain index] is the cipher index. A seeded Fisher-Yates shuffle is
## turned into a derangement by swapping each fixed point with its successor.
make_key : U64 -> List(U8)
make_key = |seed| {
    start = U64.bitwise_xor(seed, 6364136223846793005)
    shuffled = List.fold(
        shuffle_steps,
        { rng: start, perm: alphabet_indexes },
        |acc, i| {
            next = Rng.step(acc.rng)
            { rng: next, perm: swap_at(acc.perm, i, next % (i + 1)) }
        },
    )
    List.fold(List.map_with_index(List.repeat(0, 26), |_zero, i| i), shuffled.perm, |perm, i|
        if RocText.byte_at(perm, i).to_u64() == i { swap_at(perm, i, (i + 1) % 26) } else { perm })
}

quote_of : Model -> Quote
quote_of = |model| List.get(quotes, model.quote) ?? { text: "", author: "" }

cipher_bytes : Model -> List(U8)
cipher_bytes = |model| List.map(Str.to_utf8(quote_of(model).text), |b|
    if is_upper(b) { 65 + RocText.byte_at(model.key, letter_index(b)) } else { b })

## Distinct cipher letters in reading order.
cipher_letters : Model -> List(U8)
cipher_letters = |model| distinct_letters(cipher_bytes(model))

distinct_letters : List(U8) -> List(U8)
distinct_letters = |bytes| List.fold(bytes, [], |acc, b|
    if is_upper(b) and !List.contains(acc, b) { List.append(acc, b) } else { acc })

plain_for : Model, U8 -> U8
plain_for = |model, c| {
    if !is_upper(c) {
        0
    } else {
        target = c - 65
        List.fold(List.map_with_index(model.key, |k, p| { k: k, p: p }), 0, |acc, pair|
            if pair.k == target { 65 + pair.p.to_u8_wrap() } else { acc })
    }
}

guess_for : Model, U8 -> U8
guess_for = |model, c| if is_upper(c) { RocText.byte_at(model.guesses, letter_index(c)) } else { 0 }

decode_byte : Model, U8 -> U8
decode_byte = |model, b| {
    if !is_upper(b) {
        b
    } else {
        g = guess_for(model, b)
        if g == 0 { 95 } else { g }
    }
}

cipher_text : Model -> Str
cipher_text = |model| bytes_to_str(cipher_bytes(model), "")

decoded_text : Model -> Str
decoded_text = |model| bytes_to_str(List.map(cipher_bytes(model), |b| decode_byte(model, b)), "")

## Plain letters that more than one cipher letter is read as.
conflicts : Model -> List(U8)
conflicts = |model| {
    assigned = List.keep_if(model.guesses, |g| g != 0)
    List.fold(assigned, [], |acc, g|
        if !List.contains(acc, g) and List.count_if(assigned, |h| h == g) > 1 { List.append(acc, g) } else { acc })
}

count_of : List(U8), U8 -> U64
count_of = |bytes, c| List.count_if(bytes, |b| b == c)

## Cipher letters, most frequent first, ties in reading order.
frequency_order : Model -> List(U8)
frequency_order = |model| {
    bytes = cipher_bytes(model)
    letters = distinct_letters(bytes)
    top = List.fold(letters, 0, |acc, c| max_u64(acc, count_of(bytes, c)))
    List.fold(List.map_with_index(List.repeat(0, top), |_zero, i| top - i), [], |acc, k|
        List.concat(acc, List.keep_if(letters, |c| count_of(bytes, c) == k)))
}

mapped_count : Model -> U64
mapped_count = |model| List.count_if(cipher_letters(model), |c| guess_for(model, c) != 0)

guess_string : Model -> Str
guess_string = |model| bytes_to_str(List.map(model.guesses, |g| if g == 0 { 46 } else { g }), "")

# --- views and records --------------------------------------------------------

view : Model -> Str
view = |model| {
    bytes = cipher_bytes(model)
    clashes = conflicts(model)
    entries = List.map(frequency_order(model), |c| {
        g = guess_for(model, c)
        shown = if g == 0 { "?" } else { letter_str(g) }
        mark = if g != 0 and List.contains(clashes, g) { "!" } else { "" }
        "${letter_str(c)}→${shown}${mark}×${count_of(bytes, c).to_str()}"
    })
    total = List.len(cipher_letters(model))
    clash_note = if List.len(clashes) == 0 { "" } else { " · Conflict on ${letters_str(clashes)}" }
    danger = if !finished(model) and moves_left(model) <= 3 {
        "\nDANGER: only ${moves_left(model).to_str()} moves left before this round is lost!"
    } else {
        ""
    }
    notice_line = if model.notice == "" { "" } else { "\n${model.notice}" }
    status = if model.won {
        "SOLVED in ${model.moves.to_str()} moves with ${model.hints.to_str()} hints · ${points(model).to_str()} pts · Grade ${grade(model)} — ${quote_of(model).author}"
    } else if model.lost {
        "LOST · ${points(model).to_str()} pts · Grade ${grade(model)} — it was: ${quote_of(model).text} (${quote_of(model).author})"
    } else {
        "Level ${model.level.to_str()} · Mapped ${mapped_count(model).to_str()}/${total.to_str()} · Moves left ${moves_left(model).to_str()}/${budget(model).to_str()} · Hints ${model.hints.to_str()}/${hint_cap.to_str()} (debt ${public_points(model).to_str()} pts)${clash_note}"
    }
    buttons = if finished(model) { "Buttons: next | reset | new" } else { "Buttons: hint | undo | new | reset | give up" }
    "CRYPTOGRAM  seed=${model.seed.to_str()}\nGOAL: decode the quote before your moves run out; no letter stands for itself.\n${cipher_text(model)}\n${decoded_text(model)}\nKey ${Str.join_with(entries, " ")}\n${status}${danger}${notice_line}\n${help_line}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## Public projection: the cipher text, the player's own guesses and counts.
## The key, the quote and the author stay hidden until the game is won.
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
id_raw_records = |model| {
    bytes = cipher_bytes(model)
    clashes = conflicts(model)
    mapping = List.map(frequency_order(model), |c| {
        g = guess_for(model, c)
        RocJson.Object([
            { key: "cipher", value: RocJson.String(letter_str(c)) },
            { key: "plain", value: RocJson.String(if g == 0 { "" } else { letter_str(g) }) },
            { key: "count", value: RocJson.Number(count_of(bytes, c).to_str()) },
            { key: "conflict", value: RocJson.Bool(g != 0 and List.contains(clashes, g)) },
        ])
    })
    total = List.len(cipher_letters(model))
    RocJson.encode_or(RocJson.Object([
        { key: "app_id", value: RocJson.String("cryptogram") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "ciphertext", value: RocJson.String(cipher_text(model)) },
        { key: "decoded", value: RocJson.String(decoded_text(model)) },
        { key: "mapping", value: RocJson.Array(mapping) },
        { key: "conflicts", value: RocJson.Array(List.map(clashes, |g| RocJson.String(letter_str(g)))) },
        { key: "mapped_letters", value: RocJson.Number(mapped_count(model).to_str()) },
        { key: "total_letters", value: RocJson.Number(total.to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "score", value: RocJson.Number(public_points(model).to_str()) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "moves_left", value: RocJson.Number(moves_left(model).to_str()) },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "grade", value: RocJson.String(if finished(model) { grade(model) } else { "" }) },
        { key: "author", value: RocJson.String(if finished(model) { quote_of(model).author } else { "" }) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "lost", value: RocJson.Bool(model.lost) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("cryptogram") },
            { key: "result_kind", value: RocJson.String("completion") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(if model.won { "won" } else if model.lost { "lost" } else { "in_progress" }) },
            { key: "score", value: RocJson.Number(public_points(model).to_str()) },
            { key: "summary", value: RocJson.String("${mapped_count(model).to_str()}/${total.to_str()} letters mapped, ${model.hints.to_str()} hints") },
        ]) },
    ]), "{}")
}

## Canonical complete state: the seed and every accepted move. Additive
## fields (level/moves/lost) appear only when non-default, so an idle
## snapshot is byte-identical to the legacy v1 form; legacy snapshots
## restore with level 1, moves = history length, not lost. The transient
## notice is never stored. Forgery is bounded by replay validation below.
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
id_raw_snapshot = |model| {
    base = [
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "history", value: RocJson.from_strings(model.history) },
        { key: "guesses", value: RocJson.String(guess_string(model)) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
    ]
    extra = List.concat(
        if model.level != 1 { [{ key: "level", value: RocJson.Number(model.level.to_str()) }] } else { [] },
        List.concat(
            if model.moves != List.len(model.history) { [{ key: "moves", value: RocJson.Number(model.moves.to_str()) }] } else { [] },
            if model.lost { [{ key: "lost", value: RocJson.Bool(Bool.True) }] } else { [] },
        ),
    )
    RocJson.encode_or(RocJson.Object(List.concat(base, extra)), "{}")
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        fields_valid = List.all(["version", "seed", "history", "guesses", "hints", "won"], |key| has_field(doc, key))
        numbers_valid = RocJson.has_number_u64(doc, "version") and RocJson.has_number_u64(doc, "seed") and RocJson.has_number_u64(doc, "hints")
        history = RocJson.get_strings_or(doc, "history", [])
        level = if has_field(doc, "level") { RocJson.get_number_u64_or(doc, "level", 0) } else { 1 }
        moves = if has_field(doc, "moves") { RocJson.get_number_u64_or(doc, "moves", 0) } else { List.len(history) }
        lost = RocJson.get_bool_or(doc, "lost", Bool.False)
        replay = List.fold(history, { model: deal_at(RocJson.get_number_u64_or(doc, "seed", 0), level, 0), ok: Bool.True }, |acc, step| {
            next = update(acc.model, 0, step)
            { model: { ..next, moves: 0, lost: Bool.False, notice: "" }, ok: acc.ok and next != acc.model and next.notice == "" }
        })
        rebuilt = { ..replay.model, hints: RocJson.get_number_u64_or(doc, "hints", 0), moves: moves, lost: lost }
        valid = fields_valid and numbers_valid and has_array_field(doc, "history") and RocJson.get_number_u64_or(doc, "version", 0) == 1 and level >= 1 and level <= 1000 and replay.ok and rebuilt.history == history and guess_string(rebuilt) == RocJson.get_string_or(doc, "guesses", "") and replay.model.hints <= rebuilt.hints and rebuilt.hints <= hint_cap and rebuilt.won == RocJson.get_bool_or(doc, "won", Bool.False) and !(rebuilt.won and lost) and moves >= List.len(history) and moves <= budget(rebuilt) + List.len(history) and (!(has_field(doc, "moves") or has_field(doc, "lost")) or moves < budget(rebuilt) or lost or rebuilt.won)
        if valid { rebuilt } else { init(0) }
    }
    Err(_) => init(0)
}

# --- small helpers -------------------------------------------------------------

is_upper : U8 -> Bool
is_upper = |b| b >= 65 and b <= 90

letter_index : U8 -> U64
letter_index = |b| if is_upper(b) { (b - 65).to_u64() } else { 26 }

letter_str : U8 -> Str
letter_str = |b| bytes_to_str([b], "?")

letters_str : List(U8) -> Str
letters_str = |items| Str.join_with(List.map(items, letter_str), ", ")

set_byte : List(U8), U64, U8 -> List(U8)
set_byte = |items, index, value| match List.set(items, index, value) {
    Ok(next) => next
    Err(_) => items
}

swap_at : List(U8), U64, U64 -> List(U8)
swap_at = |items, i, j| {
    a = RocText.byte_at(items, i)
    b = RocText.byte_at(items, j)
    set_byte(set_byte(items, i, b), j, a)
}

bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
upper_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 97 and b <= 122 { b - 32 } else { b }), "")
max_u64 = |a, b| if a > b { a } else { b }

has_field = |json, key| match RocJson.get(json, key) { Ok(_) => Bool.True Err(_) => Bool.False }
has_array_field = |json, key| match RocJson.as_array(RocJson.get_or_null(json, key)) { Ok(_) => Bool.True Err(_) => Bool.False }

# --- deterministic test oracle ---------------------------------------------------

seeds : List(U64)
seeds = List.map_with_index(List.repeat(0, 40), |_zero, i| i)

is_derangement : List(U8) -> Bool
is_derangement = |key|
    List.len(key) == 26 and List.all(List.map_with_index(List.repeat(0, 26), |_zero, i| i), |i|
        List.count_if(key, |k| k.to_u64() == i) == 1 and RocText.byte_at(key, i).to_u64() != i)

## Letters keep their places, punctuation is untouched, no letter is itself.
cipher_shape_ok : U64 -> Bool
cipher_shape_ok = |seed| {
    model = deal(seed)
    plain = Str.to_utf8(quote_of(model).text)
    cipher = cipher_bytes(model)
    List.len(plain) == List.len(cipher) and List.all(List.map_with_index(plain, |b, i| { b: b, i: i }), |pair| {
        c = RocText.byte_at(cipher, pair.i)
        if is_upper(pair.b) { is_upper(c) and c != pair.b and plain_for(model, c) == pair.b } else { c == pair.b }
    })
}

solve_by_map : Model -> Model
solve_by_map = |model| List.fold(cipher_letters(model), model, |m, c| update(m, 0, "${letter_str(c)}=${letter_str(plain_for(m, c))}"))

solve_by_hint : Model -> Model
solve_by_hint = |model| List.fold(cipher_letters(model), model, |m, _c| update(m, 0, "hint"))

fixture : Model
fixture = deal(5)

first_cipher : U8
first_cipher = List.first(cipher_letters(fixture)) ?? 65

second_cipher : U8
second_cipher = List.get(cipher_letters(fixture), 1) ?? 66

unused_cipher : U8
unused_cipher = List.fold(List.map(alphabet_indexes, |i| 65 + i), 0, |acc, b|
    if acc == 0 and !List.contains(cipher_letters(fixture), b) { b } else { acc })

expect deal(5) == fixture
expect fixture.quote == 5 and quote_of(fixture).text == "FORTUNE FAVORS THE BOLD."
expect List.all(seeds, |s| is_derangement(make_key(s)))
expect List.all(seeds, cipher_shape_ok)
expect make_key(1) != make_key(2)
expect List.all(List.map_with_index(quotes, |_q, i| i), |i| deal(i).quote == i)
expect decoded_text(fixture) == "_______ ______ ___ ____."
expect !fixture.won and mapped_count(fixture) == 0 and conflicts(fixture) == []

# Illegal input never changes game state (snapshot-identical) but always
# explains itself in the notice; `reset junk` must not reset.
expect List.all([
    "nonsense",
    "",
    "${letter_str(first_cipher)}=${letter_str(first_cipher)}",
    "${letter_str(unused_cipher)}=E",
    "clear ${letter_str(first_cipher)}",
    "${letter_str(first_cipher)}=.",
    "${letter_str(first_cipher)}=1",
    "map ${letter_str(first_cipher)}",
    "hint now",
    "reset junk",
    "new please",
    Str.join_with(List.repeat("A", 70), ""),
], |cmd| {
    after = update(fixture, 0, cmd)
    after.guesses == fixture.guesses and after.history == fixture.history and after.notice != "" and snapshot(after) == snapshot(fixture)
})
expect update(update(fixture, 0, "hint"), 0, "reset junk").history == ["hint"]

# Guessing, repeating a guess, clearing and case-insensitive input.
expect {
    lower = bytes_to_str([first_cipher + 32, 61, 113], "")
    one = update(fixture, 0, lower)
    guess_for(one, first_cipher) == 81 and update(one, 0, lower).notice != "" and update(one, 0, lower).history == one.history and one.history == ["map ${letter_str(first_cipher)} Q"] and update(one, 0, "clear ${letter_str(first_cipher)}").guesses == fixture.guesses
}

# Two cipher letters read as one plain letter are a conflict.
expect {
    p = if plain_for(fixture, first_cipher) == 90 or plain_for(fixture, second_cipher) == 90 { 89 } else { 90 }
    both = update(update(fixture, 0, "map ${letter_str(first_cipher)} ${letter_str(p)}"), 0, "map ${letter_str(second_cipher)} ${letter_str(p)}")
    conflicts(both) == [p] and !both.won and Str.contains(view(both), "!") and Str.contains(view(both), "Conflict on ${letter_str(p)}")
}

# A hint fixes the first letter and clears any other cipher letter read as it.
expect {
    p = plain_for(fixture, first_cipher)
    misread = update(fixture, 0, "map ${letter_str(second_cipher)} ${letter_str(p)}")
    hinted = update(misread, 0, "hint")
    guess_for(hinted, first_cipher) == p and guess_for(hinted, second_cipher) == 0 and hinted.hints == 1 and conflicts(hinted) == []
}

# Solving by mapping wins with the quote decoded; the won game is frozen.
expect {
    won = solve_by_map(fixture)
    won.won and decoded_text(won) == quote_of(fixture).text and won.hints == 0 and update(won, 0, "hint").notice != "" and update(won, 0, "clear ${letter_str(first_cipher)}").guesses == won.guesses and update(won, 0, "reset") == fixture
}

# Hints alone can no longer solve it: capped at 3, costed into debt, and
# undo/reset/new never refund the cap or the debt.
expect List.all(seeds, |s| {
    capped = solve_by_hint(deal(s))
    !capped.won and capped.hints == hint_cap and points(capped) < 0 and public_points(capped) == 0 - 225
})
expect {
    hinted = update(update(update(fixture, 0, "hint"), 0, "hint"), 0, "hint")
    fourth = update(hinted, 0, "hint")
    fourth.hints == 3 and fourth.notice != "" and update(hinted, 0, "undo").hints == 3 and update(hinted, 0, "reset").hints == 3 and update(hinted, 0, "new").hints == 3 and update(hinted, 0, "reset").guesses == fixture.guesses
}

# Snapshot and restore round-trip at every step of a game.
expect {
    walk = List.fold(cipher_letters(fixture), { model: fixture, ok: restore(snapshot(fixture)) == fixture }, |acc, c| {
        next = update(acc.model, 0, "map ${letter_str(c)} ${letter_str(plain_for(fixture, c))}")
        { model: next, ok: acc.ok and restore(snapshot(next)) == next }
    })
    walk.ok and walk.model.won and restore(snapshot(walk.model)) == walk.model
}
expect restore("not json") == init(0)

# `new` deals the next puzzle, even after a win or from the largest seed.
expect update(fixture, 0, "new") == init(fixture.seed + 1) and update(solve_by_map(fixture), 0, "NEW") == init(fixture.seed + 1) and update(init(18446744073709551615), 0, "new") == init(0)
expect restore("{\"version\":1,\"seed\":5,\"history\":[],\"guesses\":\"..........................\",\"hints\":0,\"won\":false}") == fixture
expect restore("{\"version\":1,\"seed\":5,\"history\":[],\"guesses\":\"..........................\",\"hints\":0,\"won\":true}") == init(0)
expect restore("{\"version\":1,\"seed\":5,\"history\":[\"hint\"],\"guesses\":\"..........................\",\"hints\":1,\"won\":false}") == init(0)
expect restore("{\"version\":1,\"seed\":5,\"history\":[\"reset\"],\"guesses\":\"..........................\",\"hints\":0,\"won\":false}") == init(0)
## Undo costs a move and keeps hint debt; no live right-count/score oracle.
expect {
    undone = update(update(fixture, 0, "hint"), 0, "undo")
    undone.guesses == fixture.guesses and undone.hints == 1 and undone.moves == 2 and restore(snapshot(undone)) == undone
}
expect update(fixture, 0, "undo").notice != ""
expect {
    hinted = update(fixture, 0, "hint")
    correct_count(hinted) == 1 and points(hinted) == 0 - 25 and public_points(hinted) == 0 - 75 and !Str.contains(view(hinted), "Right") and Str.contains(view(hinted), "GOAL:") and Str.contains(view(hinted), "Buttons: hint | undo | new | reset | give up")
}
expect points(solve_by_map(fixture)) == (correct_count(solve_by_map(fixture)) * 50 + 500).to_i64_wrap()

# Every declared button label works typed, in both states; aliases and
# spaced forms canonicalise to the same history.
expect update(fixture, 0, "hint").hints == 1 and update(update(fixture, 0, "hint"), 0, "undo").guesses == fixture.guesses and update(fixture, 0, "new").seed == fixture.seed + 1 and update(update(fixture, 0, "hint"), 0, "reset").guesses == fixture.guesses and update(fixture, 0, "give up").lost
expect {
    won = solve_by_map(fixture)
    Str.contains(view(won), "Buttons: next | reset | new") and Str.contains(view(won), "Grade S") and update(won, 0, "next").level == 2 and update(won, 0, "next").seed == fixture.seed + 1 and budget(update(won, 0, "next")) < budget(deal(fixture.seed + 1)) + 2 and update(fixture, 0, "next").notice != ""
}
expect update(fixture, 0, "  h ").history == ["hint"] and update(fixture, 0, "  ${letter_str(first_cipher)} = q ").history == ["map ${letter_str(first_cipher)} Q"] and update(fixture, 0, "${letter_str(first_cipher)} q").history == ["map ${letter_str(first_cipher)} Q"]

# Losing: waste the whole move budget (DANGER shows near the end), grade F,
# frozen afterwards, next escalates with a clean hint allowance.
expect {
    p = if first_cipher == 81 { 90 } else { 81 }
    waste = |m, _i| if guess_for(m, first_cipher) == 0 { update(m, 0, "map ${letter_str(first_cipher)} ${letter_str(p)}") } else { update(m, 0, "clear ${letter_str(first_cipher)}") }
    near = List.fold(List.repeat(0, budget(fixture) - 3), fixture, waste)
    lost = List.fold(List.repeat(0, 3), near, waste)
    Str.contains(view(near), "DANGER") and lost.lost and !lost.won and grade(lost) == "F" and Str.contains(view(lost), "LOST") and update(lost, 0, "hint").notice != "" and update(lost, 0, "undo").notice != "" and update(lost, 0, "next").level == 2 and restore(snapshot(lost)) == lost
}
expect {
    gave = update(update(fixture, 0, "hint"), 0, "give up")
    gave.lost and grade(gave) == "F" and restore(snapshot(gave)) == gave and update(gave, 0, "reset").hints == 1
}
# Idle snapshot is byte-identical to legacy; forged cap/level are rejected.
expect !Str.contains(snapshot(fixture), "level") and !Str.contains(snapshot(fixture), "moves") and !Str.contains(snapshot(fixture), "lost") and !Str.contains(snapshot(fixture), "notice")
expect restore("{\"version\":1,\"seed\":5,\"history\":[],\"guesses\":\"..........................\",\"hints\":9,\"won\":false}") == init(0)
expect restore("{\"version\":1,\"seed\":5,\"history\":[],\"guesses\":\"..........................\",\"hints\":0,\"won\":false,\"level\":0}") == init(0)

# Hidden information: the quote and its author stay out of the records.
expect {
    hinted = update(fixture, 0, "hint")
    List.all([fixture, hinted], |m| !Str.contains(records(m), quote_of(m).text) and !Str.contains(records(m), quote_of(m).author) and !Str.contains(view(m), quote_of(m).author)) and Str.contains(records(solve_by_map(fixture)), quote_of(fixture).author)
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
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
