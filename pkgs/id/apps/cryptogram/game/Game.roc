import lib.RocText
import lib.RocJson
import rng.Rng

# Cryptogram: a quote enciphered with a seeded monoalphabetic substitution in
# which no letter stands for itself. The player reads each cipher letter as a
# plain letter; the game is won when every cipher letter in the quote is read
# correctly. Letters are ASCII bytes; the key and the quote never leave the
# model except through the decoded text the player has already guessed.

Quote : { text : Str, author : Str }

Command : [Reset, New, Hint, Undo, Map(U8, U8), Clear(U8), Invalid]

Model : {
    seed : U64,
    quote : U64,
    key : List(U8),
    guesses : List(U8),
    hints : U64,
    history : List(Str),
    won : Bool,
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

help_line : Str
help_line = "Type X=Y to read cipher X as Y, X=. to clear it  [hint] [undo] [new] [reset]"

init : U64 -> Model
init = |seed| deal(seed)

deal : U64 -> Model
deal = |seed| {
    key = make_key(seed)
    {
        seed: seed,
        quote: seed % List.len(quotes),
        key: key,
        guesses: List.repeat(0, 26),
        hints: 0,
        history: [],
        won: Bool.False,
    }
}

update : Model, U64, Str -> Model
update = |model, _player, raw| match parse_command(raw) {
    Reset => deal(model.seed)
    New => deal(if model.seed == 18446744073709551615 { 0 } else { model.seed + 1 })
    Hint => hint(model)
    Undo => undo(model)
    Map(c, p) => map_letter(model, c, p)
    Clear(c) => clear_letter(model, c)
    Invalid => model
}

## `X=Y`, `X=.`, `map X Y`, `clear X`, `hint`, `reset` and `new`, in either case.
parse_command : Str -> Command
parse_command = |raw| {
    if Str.count_utf8_bytes(raw) > 64 {
        Invalid
    } else {
        text = upper_ascii(Str.trim(raw))
        bytes = Str.to_utf8(text)
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        head = List.get(args, 0) ?? ""
        if text == "RESET" {
            Reset
        } else if text == "NEW" {
            New
        } else if text == "HINT" {
            Hint
        } else if text == "UNDO" {
            Undo
        } else if List.len(bytes) == 3 and RocText.byte_at(bytes, 1) == 61 {
            pair_command(RocText.byte_at(bytes, 0), RocText.byte_at(bytes, 2))
        } else if head == "MAP" and List.len(args) == 3 {
            pair_command(single(args, 1), single(args, 2))
        } else if head == "CLEAR" and List.len(args) == 2 {
            pair_command(single(args, 1), 46)
        } else {
            Invalid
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
        Invalid
    } else if is_upper(p) {
        Map(c, p)
    } else if p == 46 {
        Clear(c)
    } else {
        Invalid
    }

## A plain letter may not stand for itself, and a no-op guess is rejected.
map_letter : Model, U8, U8 -> Model
map_letter = |model, c, p| {
    legal = !model.won and List.contains(cipher_letters(model), c) and c != p and guess_for(model, c) != p
    if !legal {
        model
    } else {
        finish({ ..model,
            guesses: set_byte(model.guesses, letter_index(c), p),
            history: List.append(model.history, "map ${letter_str(c)} ${letter_str(p)}"),
        })
    }
}

clear_letter : Model, U8 -> Model
clear_letter = |model, c| {
    if model.won or guess_for(model, c) == 0 {
        model
    } else {
        finish({ ..model,
            guesses: set_byte(model.guesses, letter_index(c), 0),
            history: List.append(model.history, "clear ${letter_str(c)}"),
        })
    }
}

## Reveal the first cipher letter, in reading order, that is not yet read
## correctly. Any other cipher letter read as that plain letter is cleared.
hint : Model -> Model
hint = |model| {
    if model.won {
        model
    } else {
        match List.find_first(cipher_letters(model), |c| guess_for(model, c) != plain_for(model, c)) {
            Ok(c) => {
                p = plain_for(model, c)
                cleared = List.map(model.guesses, |g| if g == p { 0 } else { g })
                finish({ ..model,
                    guesses: set_byte(cleared, letter_index(c), p),
                    hints: model.hints + 1,
                    history: List.append(model.history, "hint"),
                })
            }
            Err(_) => model
        }
    }
}

## Undo replays the accepted history minus its last move.
undo : Model -> Model
undo = |model|
    if List.is_empty(model.history) {
        model
    } else {
        List.fold(List.drop_last(model.history, 1), deal(model.seed), |m, step| update(m, 0, step))
    }

correct_count : Model -> U64
correct_count = |model| List.count_if(cipher_letters(model), |c| guess_for(model, c) == plain_for(model, c))

## Live score: right letters pay, hints and conflicts cost, solving banks
## a bonus. Never below zero.
points : Model -> U64
points = |model| {
    earned = correct_count(model) * 50 + if model.won { 500 } else { 0 }
    costs = model.hints * 30 + List.len(conflicts(model)) * 20
    if earned > costs { earned - costs } else { 0 }
}

finish : Model -> Model
finish = |model| { ..model, won: solved(model) }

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
    status = if model.won {
        "SOLVED in ${List.len(model.history).to_str()} moves with ${model.hints.to_str()} hints · ${points(model).to_str()} pts — ${quote_of(model).author}"
    } else {
        "Mapped ${mapped_count(model).to_str()}/${total.to_str()} · Right ${correct_count(model).to_str()}/${total.to_str()} · Hints ${model.hints.to_str()} · ${points(model).to_str()} pts${clash_note}"
    }
    "CRYPTOGRAM  seed=${model.seed.to_str()}\n${cipher_text(model)}\n${decoded_text(model)}\nKey ${Str.join_with(entries, " ")}\n${status}\n${help_line}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## Public projection: the cipher text, the player's own guesses and counts.
## The key, the quote and the author stay hidden until the game is won.
records : Model -> Str
records = |model| {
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
        { key: "score", value: RocJson.Number(points(model).to_str()) },
        { key: "correct_letters", value: RocJson.Number(correct_count(model).to_str()) },
        { key: "moves", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "author", value: RocJson.String(if model.won { quote_of(model).author } else { "" }) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("cryptogram") },
            { key: "result_kind", value: RocJson.String("completion") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(if model.won { "won" } else { "in_progress" }) },
            { key: "score", value: RocJson.Number(points(model).to_str()) },
            { key: "summary", value: RocJson.String("${mapped_count(model).to_str()}/${total.to_str()} letters mapped, ${model.hints.to_str()} hints") },
        ]) },
    ]), "{}")
}

## Canonical complete state: the seed and every accepted move. The guesses,
## hint count and result are stored too and must agree with the replay.
snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "version", value: RocJson.Number("1") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "history", value: RocJson.from_strings(model.history) },
    { key: "guesses", value: RocJson.String(guess_string(model)) },
    { key: "hints", value: RocJson.Number(model.hints.to_str()) },
    { key: "won", value: RocJson.Bool(model.won) },
]), "{}")

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        fields_valid = List.all(["version", "seed", "history", "guesses", "hints", "won"], |key| has_field(doc, key))
        numbers_valid = RocJson.has_number_u64(doc, "version") and RocJson.has_number_u64(doc, "seed") and RocJson.has_number_u64(doc, "hints")
        history = RocJson.get_strings_or(doc, "history", [])
        replay = List.fold(history, { model: deal(RocJson.get_number_u64_or(doc, "seed", 0)), ok: Bool.True }, |acc, step| {
            next = update(acc.model, 0, step)
            { model: next, ok: acc.ok and next != acc.model }
        })
        rebuilt = replay.model
        valid = fields_valid and numbers_valid and has_array_field(doc, "history") and RocJson.get_number_u64_or(doc, "version", 0) == 1 and replay.ok and rebuilt.history == history and guess_string(rebuilt) == RocJson.get_string_or(doc, "guesses", "") and rebuilt.hints == RocJson.get_number_u64_or(doc, "hints", 0) and rebuilt.won == RocJson.get_bool_or(doc, "won", Bool.False)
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

# Illegal input never changes state.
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
    Str.join_with(List.repeat("A", 70), ""),
], |cmd| update(fixture, 0, cmd) == fixture)

# Guessing, repeating a guess, clearing and case-insensitive input.
expect {
    lower = bytes_to_str([first_cipher + 32, 61, 113], "")
    one = update(fixture, 0, lower)
    guess_for(one, first_cipher) == 81 and update(one, 0, lower) == one and one.history == ["map ${letter_str(first_cipher)} Q"] and update(one, 0, "clear ${letter_str(first_cipher)}").guesses == fixture.guesses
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
    won.won and decoded_text(won) == quote_of(fixture).text and won.hints == 0 and update(won, 0, "hint") == won and update(won, 0, "clear ${letter_str(first_cipher)}") == won and update(won, 0, "reset") == fixture
}

# Solving with hints alone also wins, one hint per distinct letter.
expect List.all(seeds, |s| {
    won = solve_by_hint(deal(s))
    won.won and won.hints == List.len(cipher_letters(won)) and decoded_text(won) == quote_of(won).text
})

# Snapshot and restore round-trip at every step of a game.
expect {
    walk = List.fold(cipher_letters(fixture), { model: fixture, ok: restore(snapshot(fixture)) == fixture }, |acc, c| {
        next = update(update(acc.model, 0, "hint"), 0, "map ${letter_str(c)} ${letter_str(plain_for(fixture, c))}")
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
## Lane RN: undo, live right-count and score, button row.
expect update(update(fixture, 0, "hint"), 0, "undo") == fixture
expect update(fixture, 0, "undo") == fixture
expect {
    hinted = update(fixture, 0, "hint")
    correct_count(hinted) == 1 and points(hinted) == 20 and Str.contains(view(hinted), "Right 1/") and Str.contains(view(hinted), "[undo]")
}
expect points(solve_by_map(fixture)) == correct_count(solve_by_map(fixture)) * 50 + 500

# Hidden information: the quote and its author stay out of the records.
expect {
    hinted = update(fixture, 0, "hint")
    List.all([fixture, hinted], |m| !Str.contains(records(m), quote_of(m).text) and !Str.contains(records(m), quote_of(m).author) and !Str.contains(view(m), quote_of(m).author)) and Str.contains(records(solve_by_map(fixture)), quote_of(fixture).author)
}
