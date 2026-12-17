import kit.Commands
import kit.Panel

## Password Entropy & Passphrase Estimator (#26183).
##
## Estimates the entropy of a password from its length and the character
## classes it uses, makes passphrases from a bundled 7,776-word list with a
## seeded generator, and shows how long an average guesser would take at
## three stated guess rates.
##
## The password itself is never kept: `check` reduces it to its length and
## classes at once, and the state, records and snapshot hold only those.
## All arithmetic is integer: base-2 logarithms are fixed point with 30
## fractional bits, so no floating point is involved.

App := {}.{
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
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

## `kind` is "" before any result, then "shape", "random", "phrase" or
## "word". `classes` holds the letters l, u, d and s for a shape.
Model : {
    kind : Str,
    length : U64,
    pool : U64,
    classes : Str,
    seed : U64,
    words : List(Str),
    message : Str,
    ok : Bool,
}

title = "Password Entropy"
app_id = "password-entropy"
help = "Enter check and a password, phrase and a word count, or random with a pool size and length. Try check Tr0ub4dor&3, phrase 5 42 or random 94 12"

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

init : U64 -> Model
init = |_seed| { kind: "", length: 0, pool: 0, classes: "", seed: 0, words: [], message: help, ok: Bool.True }

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 200) {
    TooLong => fail(model, "Use at most 200 UTF-8 bytes. Enter help for an example.")
    Multiline => fail(model, Commands.multiline_message)
    Help => { ..model, ok: Bool.True, message: "Entropy assumes every character or word was picked at random; a password a person chose is usually much weaker. Guess times are for the average case, half the space. ${help}" }
    Reset => init(0)
    Example => apply(model, ["phrase", "5", "7"])
    Submit(words) => apply(model, words)
}

fail : Model, Str -> Model
fail = |model, message| { ..model, ok: Bool.False, message }

apply : Model, List(Str) -> Model
apply = |model, words| {
    command = arg(words, 0)
    count = List.len(words)
    if command == "check" and count == 2 {
        check(model, arg(words, 1))
    } else if command == "shape" and count == 3 {
        shape(model, arg(words, 1), arg(words, 2))
    } else if command == "random" and count == 3 {
        random(model, arg(words, 1), arg(words, 2))
    } else if command == "phrase" and (count == 2 or count == 3) {
        phrase(model, arg(words, 1), if count == 3 { arg(words, 2) } else { "0" })
    } else if command == "word" and count == 2 {
        dice_word(model, arg(words, 1))
    } else {
        fail(model, help)
    }
}

## ---- password shape ------------------------------------------------------------

max_length : U64
max_length = 128

## Reduce a password to its length and character classes, then forget it.
check : Model, Str -> Model
check = |model, password| {
    bytes = Str.to_utf8(password)
    if List.any(bytes, |b| b < 33 or b > 126) {
        fail(model, "Use printable ASCII characters only; spaces split the command.")
    } else if List.len(bytes) > max_length {
        fail(model, "Use a password of at most 128 characters.")
    } else {
        lower = if List.any(bytes, |b| b >= 97 and b <= 122) { "l" } else { "" }
        upper = if List.any(bytes, |b| b >= 65 and b <= 90) { "u" } else { "" }
        digit = if List.any(bytes, |b| b >= 48 and b <= 57) { "d" } else { "" }
        symbol = if List.any(bytes, |b| !(is_alnum(b))) { "s" } else { "" }
        shape(model, List.len(bytes).to_str(), "${lower}${upper}${digit}${symbol}")
    }
}

is_alnum : U8 -> Bool
is_alnum = |b| (b >= 48 and b <= 57) or (b >= 65 and b <= 90) or (b >= 97 and b <= 122)

## Estimate from a length and the class letters l, u, d and s, in that
## order, each at most once.
shape : Model, Str, Str -> Model
shape = |model, length_text, classes| {
    length = whole(length_text)
    letters = Str.to_utf8(classes)
    canonical = List.keep_if(Str.to_utf8("luds"), |b| List.contains(letters, b))
    if length < 1 or length > max_length {
        fail(model, "Use a length from 1 to 128 characters.")
    } else if List.is_empty(letters) or canonical != letters {
        fail(model, "Name the classes with l, u, d and s in that order, such as luds or ld.")
    } else {
        pool = List.fold(letters, 0, |sum, b| sum + class_size(b))
        { kind: "shape", length, pool, classes, seed: 0, words: [], ok: Bool.True, message: "Assumes each character was picked at random from these classes; the password itself is not kept." }
    }
}

class_size : U8 -> U64
class_size = |b| if b == 108 or b == 117 { 26 } else if b == 100 { 10 } else { 32 }

class_names : Str -> Str
class_names = |classes| {
    letters = Str.to_utf8(classes)
    names = List.keep_if(
        [
            if List.contains(letters, 108) { "lowercase" } else { "" },
            if List.contains(letters, 117) { "uppercase" } else { "" },
            if List.contains(letters, 100) { "digits" } else { "" },
            if List.contains(letters, 115) { "symbols" } else { "" },
        ],
        |name| name != "",
    )
    Str.join_with(names, ", ")
}

## A random string of `length` symbols drawn from a pool of `pool`.
random : Model, Str, Str -> Model
random = |model, pool_text, length_text| {
    pool = whole(pool_text)
    length = whole(length_text)
    if pool < 2 or pool > 1000000 {
        fail(model, "Use a pool of 2 to 1000000 symbols.")
    } else if length < 1 or length > 1000 {
        fail(model, "Use a length from 1 to 1000.")
    } else {
        { kind: "random", length, pool, classes: "", seed: 0, words: [], ok: Bool.True, message: "Each symbol is picked at random and independently from the pool." }
    }
}

## ---- word list -----------------------------------------------------------------

## The bundled list: 7,776 five-letter words, one for each roll of five
## six-sided dice. Word i is a syllable from `first`, one from `second` and
## an ending from `ends`, so every word is different and easy to say.
list_size : U64
list_size = 7776

consonants : List(Str)
consonants = ["b", "d", "f", "g", "k", "l", "m", "n", "p", "r", "s", "t"]

first : List(Str)
first = syllables(["a", "i", "o"])

second : List(Str)
second = syllables(["e", "u", "a"])

syllables : List(Str) -> List(Str)
syllables = |vowels| List.fold(consonants, [], |acc, c| List.concat(acc, List.map(vowels, |v| Str.concat(c, v))))

ends : List(Str)
ends = ["n", "r", "s", "t", "l", "k"]

word_at : U64 -> Str
word_at = |i| "${List.get(first, i / 216) ?? ""}${List.get(second, (i / 6) % 36) ?? ""}${List.get(ends, i % 6) ?? ""}"

## The word for five dice, such as 35214.
dice_word : Model, Str -> Model
dice_word = |model, dice| {
    bytes = Str.to_utf8(dice)
    if List.len(bytes) != 5 or List.any(bytes, |b| b < 49 or b > 54) {
        fail(model, "Enter five dice, each 1 to 6, such as word 35214.")
    } else {
        index = List.fold(bytes, 0, |acc, b| acc * 6 + (b - 49).to_u64())
        { kind: "word", length: 1, pool: list_size, classes: dice, seed: 0, words: [word_at(index)], ok: Bool.True, message: "Roll five dice for each word to make a passphrase by hand." }
    }
}

rng_next : U64 -> U64
rng_next = |state| {
    s = if state == 0 { 88172645463325252 } else { state }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

## Words drawn uniformly from the list; values past the last whole multiple
## of 7,776 are drawn again, so no word is more likely than another.
draw_words : U64, U64 -> List(Str)
draw_words = |seed, count| {
    fair = 18446744073709551615 - 18446744073709551615 % list_size
    start = rng_next(U64.bitwise_xor(seed, 11400714819323198485))
    List.fold(range(0, count * 8), { words: [], state: start }, |acc, _k| {
        if List.len(acc.words) >= count {
            acc
        } else {
            s = rng_next(acc.state)
            if s >= fair { { ..acc, state: s } } else { { words: List.append(acc.words, word_at(s % list_size)), state: s } }
        }
    }).words
}

phrase : Model, Str, Str -> Model
phrase = |model, count_text, seed_text| {
    count = whole(count_text)
    seed = match U64.from_str(seed_text) {
        Ok(v) => v
        Err(_) => 18446744073709551615
    }
    if count < 1 or count > 20 {
        fail(model, "Choose 1 to 20 words.")
    } else if seed == 18446744073709551615 {
        fail(model, "Use a whole-number seed, such as phrase 5 42.")
    } else {
        { kind: "phrase", length: count, pool: list_size, classes: "", seed, words: draw_words(seed, count), ok: Bool.True, message: "The same seed always gives the same words. Use a secret seed or dice for a real passphrase." }
    }
}

## ---- fixed-point logarithms -----------------------------------------------------

one : U64
one = 1073741824

## log2(n) for n >= 1, with 30 fractional bits.
log2q : U64 -> U64
log2q = |n| {
    k = List.fold(range(1, 64), 0, |acc, j| if n >= pow2(j) { j } else { acc })
    start = n * one / pow2(k)
    frac = List.fold(range(0, 30), { y: start, f: 0 }, |acc, _i| {
        y = acc.y * acc.y / one
        if y >= 2 * one { { y: y / 2, f: acc.f * 2 + 1 } } else { { y, f: acc.f * 2 } }
    }).f
    k * one + frac
}

pow2 : U64 -> U64
pow2 = |k| List.fold(range(0, k), 1, |acc, _i| acc * 2)

## 2^(2^-i) for i = 1 to 30, with 30 fractional bits.
roots : List(U64)
roots = [1518500250, 1276901417, 1170923762, 1121280436, 1097253708, 1085434106, 1079572136, 1076653033, 1075196443, 1074468888, 1074105294, 1073923544, 1073832680, 1073787251, 1073764537, 1073753181, 1073747502, 1073744663, 1073743244, 1073742534, 1073742179, 1073742001, 1073741913, 1073741868, 1073741846, 1073741835, 1073741830, 1073741827, 1073741825, 1073741825]

## 2^x for x with 30 fractional bits and a small whole part, with 30
## fractional bits.
exp2q : U64 -> U64
exp2q = |x| {
    whole_part = x / one
    frac = x % one
    scaled = List.fold(range(0, 30), one, |acc, i| {
        if (frac / pow2(29 - i)) % 2 == 1 { acc * (List.get(roots, i) ?? one) / one } else { acc }
    })
    scaled * pow2(whole_part)
}

bits_q : Model -> U64
bits_q = |model| model.length * log2q(model.pool)

## Tenths of a bit, rounded half up.
tenths : U64 -> Str
tenths = |q| {
    t = (q * 10 + one / 2) / one
    "${(t / 10).to_str()}.${(t % 10).to_str()}"
}

strength : U64 -> Str
strength = |q| {
    bits = q / one
    if bits < 28 {
        "very weak"
    } else if bits < 36 {
        "weak"
    } else if bits < 60 {
        "fair"
    } else if bits < 128 {
        "strong"
    } else {
        "very strong"
    }
}

## ---- guess times ---------------------------------------------------------------

rates : List({ power : U64, label : Str })
rates = [
    { power: 3, label: "1,000 guesses a second (online, rate-limited)" },
    { power: 9, label: "1 billion guesses a second (offline, fast hash)" },
    { power: 14, label: "100 trillion guesses a second (large cluster)" },
]

units : List({ name : Str, seconds : U64 })
units = [
    { name: "second", seconds: 1 },
    { name: "minute", seconds: 60 },
    { name: "hour", seconds: 3600 },
    { name: "day", seconds: 86400 },
    { name: "year", seconds: 31557600 },
]

## Average time to find the secret: half the space, at 10^power guesses a
## second, in the largest unit that fits. Years from 1,000 up are written
## as a mantissa and a power of ten.
crack_time : U64, U64 -> Str
crack_time = |q, power| {
    sub = one + power * log2q(10)
    if q < sub {
        "under a second"
    } else {
        v = q - sub
        unit = List.fold(units, { name: "second", log: 0 }, |acc, u| {
            l = log2q(u.seconds)
            if v >= l { { name: u.name, log: l } } else { acc }
        })
        x = v - unit.log
        if unit.name != "year" or x < log2q(1000) {
            value = (exp2q(x) + one / 2) / one
            plural = if value == 1 { "" } else { "s" }
            "about ${value.to_str()} ${unit.name}${plural}"
        } else {
            l10 = log2q(10)
            e = x / l10
            m = (exp2q(x - e * l10) * 10 + one / 2) / one
            mantissa = if m >= 100 { m / 10 } else { m }
            power10 = if m >= 100 { e + 1 } else { e }
            "about ${(mantissa / 10).to_str()}.${(mantissa % 10).to_str()} x 10^${power10.to_str()} years"
        }
    }
}

lines : Model -> List(Str)
lines = |model| {
    q = bits_q(model)
    guesses = List.map(rates, |r| "${r.label}: ${crack_time(q, r.power)}")
    summary = "${tenths(q)} bits of entropy (${strength(q)})"
    if model.kind == "shape" {
        plural = if model.length == 1 { "" } else { "s" }
        List.concat([summary, "${model.length.to_str()} character${plural} from a pool of ${model.pool.to_str()} (${class_names(model.classes)})"], guesses)
    } else if model.kind == "random" {
        List.concat([summary, "${model.length.to_str()} symbols from a pool of ${model.pool.to_str()}"], guesses)
    } else if model.kind == "phrase" {
        plural = if model.length == 1 { "" } else { "s" }
        List.concat(["Passphrase: ${Str.join_with(model.words, " ")}", summary, "${model.length.to_str()} word${plural} from a 7,776-word list, seed ${model.seed.to_str()}"], guesses)
    } else if model.kind == "word" {
        ["Dice ${model.classes}: ${Str.join_with(model.words, "")}", "Each word adds ${tenths(q)} bits"]
    } else {
        []
    }
}

## ---- snapshot and restore ------------------------------------------------------

## The canonical command for the result; a checked password is kept only
## as its shape.
snapshot : Model -> Str
snapshot = |model| {
    if model.kind == "shape" {
        "shape ${model.length.to_str()} ${model.classes}"
    } else if model.kind == "random" {
        "random ${model.pool.to_str()} ${model.length.to_str()}"
    } else if model.kind == "phrase" {
        "phrase ${model.length.to_str()} ${model.seed.to_str()}"
    } else if model.kind == "word" {
        "word ${model.classes}"
    } else {
        ""
    }
}

restore : Str -> Model
restore = |text| {
    restored = update(init(0), 1, text)
    if text != "" and restored.ok and restored.kind != "" { restored } else { init(0) }
}

## ---- helpers -------------------------------------------------------------------

range : U64, U64 -> List(U64)
range = |a, b| if b <= a { [] } else { List.map_with_index(List.repeat(0, b - a), |_z, i| a + i) }

## A whole number of at most seven digits, or 0.
whole : Str -> U64
whole = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.len(bytes) > 7 or List.any(bytes, |b| b < 48 or b > 57) {
        0
    } else {
        List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64())
    }
}

## ---- oracles (hand-checked against log2 tables) --------------------------------

## A 12-character password from all 94 printable symbols: 12 x 6.5546 =
## 78.655 bits. A 5-word passphrase from 7,776 words: 5 x 12.925 = 64.62.
expect lines(update(init(0), 1, "random 94 12")) == [
    "78.7 bits of entropy (strong)",
    "12 symbols from a pool of 94",
    "1,000 guesses a second (online, rate-limited): about 7.5 x 10^12 years",
    "1 billion guesses a second (offline, fast hash): about 7.5 x 10^6 years",
    "100 trillion guesses a second (large cluster): about 75 years",
]
expect List.drop_first(lines(update(init(0), 1, "phrase 5 42")), 1) == [
    "64.6 bits of entropy (strong)",
    "5 words from a 7,776-word list, seed 42",
    "1,000 guesses a second (online, rate-limited): about 4.5 x 10^8 years",
    "1 billion guesses a second (offline, fast hash): about 450 years",
    "100 trillion guesses a second (large cluster): about 2 days",
]
expect tenths(log2q(2)) == "1.0" and tenths(log2q(1024)) == "10.0" and tenths(log2q(10)) == "3.3"
expect exp2q(3 * one) == 8 * one

## A checked password with all four classes is the same 94-symbol pool, and
## the password never reaches the state, records or snapshot.
expect {
    m = update(init(0), 1, "check Tr0ub4dor&3xy")
    m.kind == "shape" and m.pool == 94 and m.length == 13 and snapshot(m) == "shape 13 luds" and !(Str.contains(records(m), "Tr0ub")) and !(Str.contains(view(m), "Tr0ub"))
}
expect List.first(lines(update(init(0), 1, "check abcdefgh"))) == Ok("37.6 bits of entropy (fair)")
expect List.first(lines(update(init(0), 1, "check 1234"))) == Ok("13.3 bits of entropy (very weak)")
expect List.get(lines(update(init(0), 1, "check 1234")), 2) == Ok("1,000 guesses a second (online, rate-limited): about 5 seconds")

## Word list: 7,776 distinct five-letter words, dice order, uniform draws.
expect List.len(first) == 36 and List.len(second) == 36 and word_at(0) == "baben" and word_at(7775) == "totak"
expect lines(update(init(0), 1, "word 11111")) == ["Dice 11111: baben", "Each word adds 12.9 bits"]
expect lines(update(init(0), 1, "word 66666")) == ["Dice 66666: totak", "Each word adds 12.9 bits"]
expect List.len(draw_words(42, 5)) == 5 and draw_words(42, 5) == draw_words(42, 5) and draw_words(42, 5) != draw_words(43, 5)
expect List.all(draw_words(9, 20), |w| List.len(Str.to_utf8(w)) == 5)

## Edge and malformed input give typed errors and keep the last result.
expect {
    good = update(init(0), 1, "random 94 12")
    List.all(
        ["random 1 12", "random 94 0", "random 94 1001", "random x 12", "shape 0 l", "shape 129 l", "shape 8 sl", "shape 8 x", "shape 8 ll", "phrase 0", "phrase 21", "phrase 5 x", "word 1234", "word 12370", "check", "check a b", "dance"],
        |bad| {
            m = update(good, 1, bad)
            !m.ok and lines(m) == lines(good) and snapshot(m) == snapshot(good)
        },
    )
}
expect !(update(init(0), 1, "check ${Str.join_with(List.repeat("a", 129), "")}").ok)
expect List.first(lines(update(init(0), 1, "random 2 1"))) == Ok("1.0 bits of entropy (very weak)")
expect List.get(lines(update(init(0), 1, "random 2 1")), 2) == Ok("1,000 guesses a second (online, rate-limited): under a second")
expect lines(init(0)) == [] and init(0).ok

## Save and restore reproduce the identical state and view.
expect List.all(["random 94 12", "phrase 5 42", "check Tr0ub4dor&3", "word 35214", "shape 20 lud"], |command| {
    m = update(init(0), 1, command)
    restore(snapshot(m)) == m and view(restore(snapshot(m))) == view(m)
})
expect restore("") == init(0) and restore("dance") == init(0)
expect Str.contains(view(update(init(0), 1, "example")), "Passphrase:")
