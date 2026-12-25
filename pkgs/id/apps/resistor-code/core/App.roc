import kit.Commands
import kit.Panel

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

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: view_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, help, { reset: init, example, apply })

## milliohms is the exact value; tol is tolerance in hundredths of a
## percent (500 = 5%); tempco is ppm/K, 0 when the command has none;
## saved is the canonical command that produced the result. The remaining
## fields are the additive challenge state: mode 0 idle, 1 playing,
## 2 won, 3 lost; target is the current question's exact milliohms and
## prompt its marking, both derived deterministically from seed+round_no.
Model : { milliohms : U64, tol : U64, tempco : U64, saved : Str, message : Str, ok : Bool, mode : U64, score : U64, lives : U64, streak : U64, round_no : U64, seed : U64, target : U64, prompt : Str, hinted : Bool }

title = "Resistor Code"
app_id = "resistor-code"
help = "Decode bands4 brown black red gold, bands5, bands6 (last colour is tempco), an SMD code like smd 473, an EIA-96 code like eia96 01B, or encode 4700 into bands. Colours: black brown red orange yellow green blue violet grey white, plus gold and silver. Or play the arcade challenge: challenge starts a seeded quiz, answer 4.7k (or guess) answers, hint costs 25 points, next skips a round, restart retries the seed."

init : U64 -> Model
init = |_seed| { milliohms: 0, tol: 0, tempco: 0, saved: "", message: help, ok: Bool.True, mode: 0, score: 0, lives: 0, streak: 0, round_no: 0, seed: 0, target: 0, prompt: "", hinted: Bool.False }

example : Model -> Model
example = |model| apply(model, ["bands4", "yellow", "violet", "red", "gold"])

digit : Str -> I64
digit = |color| match color {
    "black" => 0
    "brown" => 1
    "red" => 2
    "orange" => 3
    "yellow" => 4
    "green" => 5
    "blue" => 6
    "violet" => 7
    "grey" => 8
    "gray" => 8
    "white" => 9
    _ => -1
}

## Multiplier exponent: digit colours are 0..9, gold is -1, silver is -2,
## and -99 is the invalid sentinel (digit's own -1 would collide with gold).
power : Str -> I64
power = |color| match color {
    "gold" => -1
    "silver" => -2
    _ => {
        d = digit(color)
        if d < 0 { -99 } else { d }
    }
}

## Tolerance in hundredths of a percent; -1 when the colour has none.
tolerance : Str -> I64
tolerance = |color| match color {
    "brown" => 100
    "red" => 200
    "green" => 50
    "blue" => 25
    "violet" => 10
    "grey" => 5
    "gray" => 5
    "gold" => 500
    "silver" => 1000
    "none" => 2000
    _ => -1
}

tempco : Str -> I64
tempco = |color| match color {
    "brown" => 100
    "red" => 50
    "orange" => 15
    "yellow" => 25
    "blue" => 10
    "violet" => 5
    "black" => 250
    _ => -1
}

pow10 : U64 -> U64
pow10 = |n| if n == 0 { 1 } else { 10 * pow10(n - 1) }

## Exact ohms text from milliohms: whole part, then a trimmed fraction.
ohms : U64 -> Str
ohms = |milliohms| {
    whole = milliohms / 1000
    frac = milliohms % 1000
    if frac == 0 {
        whole.to_str()
    } else if frac % 100 == 0 {
        "${whole.to_str()}.${(frac / 100).to_str()}"
    } else if frac % 10 == 0 {
        tail = if frac / 10 < 10 { "0" } else { "" }
        "${whole.to_str()}.${tail}${(frac / 10).to_str()}"
    } else {
        tail = if frac < 10 { "00" } else if frac < 100 { "0" } else { "" }
        "${whole.to_str()}.${tail}${frac.to_str()}"
    }
}

percent : U64 -> Str
percent = |hundredths| {
    whole = hundredths / 100
    frac = hundredths % 100
    if frac == 0 {
        whole.to_str()
    } else if frac % 10 == 0 {
        "${whole.to_str()}.${(frac / 10).to_str()}"
    } else {
        tail = if frac < 10 { "0" } else { "" }
        "${whole.to_str()}.${tail}${frac.to_str()}"
    }
}

lines : Model -> List(Str)
lines = |model| {
    if model.saved == "" {
        []
    } else {
        base = ["Resistance: ${ohms(model.milliohms)} Ω", "Tolerance: ±${percent(model.tol)}%"]
        if model.tempco > 0 { List.append(base, "Tempco: ${model.tempco.to_str()} ppm/K") } else { base }
    }
}

## Challenge status shown under any decode result, plus the declared
## button row hosts render as default controls / text-box / terminal keys.
game_lines : Model -> List(Str)
game_lines = |model| {
    buttons = "[Challenge] [Hint] [Next] [Help]"
    if model.mode == 0 {
        [buttons]
    } else {
        status = "Score: ${model.score.to_str()} / Goal: ${challenge_goal.to_str()}  Streak: ${model.streak.to_str()}  Level: ${challenge_level(model.round_no).to_str()}  Round: ${model.round_no.to_str()}/${challenge_rounds.to_str()}  Lives: ${model.lives.to_str()}"
        headline = if model.mode == 1 {
            "Decode: ${model.prompt}"
        } else if model.mode == 2 {
            "🏆 You win! Final score ${model.score.to_str()}."
        } else {
            "Game over. Final score ${model.score.to_str()}."
        }
        base = [status, headline]
        warned = if model.mode == 1 and model.lives == 1 { List.append(base, "⚠ Danger: 1 life left!") } else { base }
        List.append(warned, buttons)
    }
}

view_lines : Model -> List(Str)
view_lines = |model| List.fold(game_lines(model), lines(model), |acc, line| List.append(acc, line))

decoded : Model, Str, U64, U64, U64 -> Model
decoded = |model, saved, milliohms, tol, ppm| {
    next = { ..model, milliohms, tol, tempco: ppm, saved, message: "", ok: Bool.True }
    { ..next, message: "Decoded ${saved}." }
}

## Shared band decoding: count is 4, 5 or 6 bands.
bands : Model, List(Str), U64 -> Model
bands = |model, words, count| {
    digits = if count == 4 { 2 } else { 3 }
    if List.len(words) != count + 1 {
        Commands.fail(model, "Enter exactly ${count.to_str()} colours after bands${count.to_str()}.")
    } else {
        d1 = digit(Commands.arg(words, 1))
        d2 = digit(Commands.arg(words, 2))
        d3 = if digits == 3 { digit(Commands.arg(words, 3)) } else { 0 }
        mult = power(Commands.arg(words, digits + 1))
        tol = tolerance(Commands.arg(words, digits + 2))
        ppm = if count == 6 { tempco(Commands.arg(words, 6)) } else { 0 }
        significand = if digits == 3 { d1 * 100 + d2 * 10 + d3 } else { d1 * 10 + d2 }
        if d1 < 0 or d2 < 0 or (digits == 3 and d3 < 0) {
            Commands.fail(model, "The first bands must be digit colours: black to white.")
        } else if mult < -2 or mult > 9 {
            Commands.fail(model, "The multiplier band must be a digit colour, gold or silver.")
        } else if tol < 0 {
            Commands.fail(model, "The tolerance band must be brown, red, green, blue, violet, grey, gold, silver or none.")
        } else if count == 6 and ppm < 0 {
            Commands.fail(model, "The tempco band must be black, brown, red, orange, yellow, blue or violet.")
        } else {
            milliohms = significand.to_u64_wrap() * pow10((mult + 3).to_u64_wrap())
            saved = Str.join_with(words, " ")
            decoded(model, saved, milliohms, tol.to_u64_wrap(), ppm.to_u64_wrap())
        }
    }
}

## Three-digit SMD: two significant digits and a power of ten, in ohms.
smd : Model, List(Str) -> Model
smd = |model, words| {
    code = Commands.arg(words, 1)
    bytes = Str.to_utf8(code)
    if List.len(words) != 2 or List.len(bytes) != 3 or List.any(bytes, |b| b < 48 or b > 57) {
        Commands.fail(model, "Enter a three-digit SMD code like smd 473.")
    } else {
        get = |i| ((List.get(bytes, i) ?? 48) - 48).to_u64()
        value = (get(0) * 10 + get(1)) * pow10(get(2)) * 1000
        decoded(model, "smd ${code}", value, 500, 0)
    }
}

## EIA-96: two digits index the E96 significand table, a letter scales it.
e96 : List(U64)
e96 = [100, 102, 105, 107, 110, 113, 115, 118, 121, 124, 127, 130, 133, 137, 140, 143, 147, 150, 154, 158, 162, 165, 169, 174, 178, 182, 187, 191, 196, 200, 205, 210, 215, 221, 226, 232, 237, 243, 249, 255, 261, 267, 274, 280, 287, 294, 301, 309, 316, 324, 332, 340, 348, 357, 365, 374, 383, 392, 402, 412, 422, 432, 442, 453, 464, 475, 487, 499, 511, 523, 536, 549, 562, 576, 590, 604, 619, 634, 649, 665, 681, 698, 715, 732, 750, 768, 787, 806, 825, 845, 866, 887, 909, 931, 953, 976]

## Letter multiplier as a power-of-ten exponent over milliohms.
eia_power : Str -> I64
eia_power = |letter| match letter {
    "A" => 0
    "B" => 1
    "C" => 2
    "D" => 3
    "E" => 4
    "F" => 5
    "X" => -1
    "Y" => -2
    "Z" => -3
    _ => -99
}

eia96 : Model, List(Str) -> Model
eia96 = |model, words| {
    code = Commands.arg(words, 1)
    bytes = Str.to_utf8(code)
    if List.len(words) != 2 or List.len(bytes) != 3 {
        Commands.fail(model, "Enter an EIA-96 code like eia96 01B: two digits and a letter.")
    } else {
        get = |i| List.get(bytes, i) ?? 0
        letter = Str.from_utf8_lossy(List.sublist(bytes, { start: 2, len: 1 }))
        scale = eia_power(letter)
        if get(0) < 48 or get(0) > 57 or get(1) < 48 or get(1) > 57 {
            Commands.fail(model, "The EIA-96 digits must run from 01 to 96.")
        } else if (get(0) - 48) * 10 + (get(1) - 48) < 1 or (get(0) - 48) * 10 + (get(1) - 48) > 96 {
            Commands.fail(model, "The EIA-96 digits must run from 01 to 96.")
        } else if scale == -99 {
            Commands.fail(model, "The EIA-96 letter must be one of A, B, C, D, E, F, X, Y or Z.")
        } else {
            significand = List.get(e96, ((get(0) - 48) * 10 + (get(1) - 48) - 1).to_u64()) ?? 0
            milliohms = if scale >= 0 {
                significand * pow10((scale + 3).to_u64_wrap())
            } else {
                significand * pow10((3 + scale).to_u64_wrap())
            }
            decoded(model, "eia96 ${code}", milliohms, 100, 0)
        }
    }
}

color_name : U64 -> Str
color_name = |d| match d {
    0 => "black"
    1 => "brown"
    2 => "red"
    3 => "orange"
    4 => "yellow"
    5 => "green"
    6 => "blue"
    7 => "violet"
    8 => "grey"
    _ => "white"
}

mult_name : I64 -> Str
mult_name = |e| match e {
    -2 => "silver"
    -1 => "gold"
    _ => color_name(e.to_u64_wrap())
}

## Parse an exact ohms amount (up to 9 whole digits, 3 decimals) to
## milliohms; 0 means unparseable (a real 0 is rejected by the caller too).
parse_ohms : Str -> U64
parse_ohms = |text| {
    bytes = Str.to_utf8(text)
    parsed = List.fold(bytes, { value: 0, dot: Bool.False, whole: 0, fraction: 0, ok: Bool.True }, |acc, b| {
        if !acc.ok {
            acc
        } else if b == 46 and !acc.dot and acc.whole > 0 {
            { ..acc, dot: Bool.True }
        } else if b < 48 or b > 57 or (acc.dot and acc.fraction >= 3) or (!acc.dot and acc.whole >= 9) {
            { ..acc, ok: Bool.False }
        } else {
            value = acc.value * 10 + (b - 48).to_u64()
            if acc.dot { { ..acc, value, fraction: acc.fraction + 1 } } else { { ..acc, value, whole: acc.whole + 1 } }
        }
    })
    if !parsed.ok or parsed.whole == 0 or (parsed.dot and parsed.fraction == 0) {
        0
    } else {
        parsed.value * pow10(3 - parsed.fraction)
    }
}

## Encode milliohms as four bands when an exact two-digit code exists.
encode : Model, List(Str) -> Model
encode = |model, words| {
    milliohms = parse_ohms(Commands.arg(words, 1))
    if List.len(words) != 2 or milliohms == 0 {
        Commands.fail(model, "Enter a resistance like encode 4700 or encode 4.7, above 0 and below 1000000000 ohms.")
    } else {
        ## Strip trailing zeros: value = sig x 10^exp, sig in milliohms/10^k.
        stripped = strip(milliohms, 0)
        sig = stripped.0
        exp = stripped.1.to_i64_wrap() - 3
        if sig < 10 or sig > 99 or exp < -2 or exp > 9 {
            Commands.fail(model, "${Commands.arg(words, 1)} ohms has no exact four-band code; try two significant digits times a power of ten.")
        } else {
            saved = "bands4 ${color_name(sig / 10)} ${color_name(sig % 10)} ${mult_name(exp)} gold"
            next = { ..model, milliohms, tol: 500, tempco: 0, saved, message: "", ok: Bool.True }
            { ..next, message: "Encoded as ${saved}." }
        }
    }
}

strip : U64, U64 -> (U64, U64)
strip = |value, zeros| if value % 10 == 0 and value >= 10 { strip(value / 10, zeros + 1) } else { (value, zeros) }

## Arcade-quarter challenge: 9 seeded rounds escalating 4-band (level 1)
## to 5-band (level 2) to SMD/EIA-96 (level 3), 3 lives, goal 600.
challenge_rounds : U64
challenge_rounds = 9

challenge_goal : U64
challenge_goal = 600

challenge_level : U64 -> U64
challenge_level = |round_no| if round_no <= 3 { 1 } else if round_no <= 6 { 2 } else { 3 }

## Deterministic LCG kept under 2^31 so the multiply never overflows U64.
challenge_rng_steps : U64, U64 -> U64
challenge_rng_steps = |value, steps| if steps == 0 { value } else { challenge_rng_steps((value * 1103515245 + 12345) % 2147483648, steps - 1) }

challenge_pick : U64, U64, U64, U64 -> U64
challenge_pick = |seed, round_no, salt, span| challenge_rng_steps(((seed % 1000003) * 1000003 + round_no * 97 + 12345) % 2147483648, salt + 1) % span

eia_letter : U64 -> Str
eia_letter = |pick| match pick {
    0 => "A"
    1 => "B"
    2 => "C"
    3 => "D"
    4 => "E"
    _ => "F"
}

## One question, with its answer taken from the existing decode helpers
## (bands/smd/eia96 on a throwaway model) so it can never disagree.
challenge_question : U64, U64 -> { prompt : Str, target : U64 }
challenge_question = |seed, round_no| {
    d1 = 1 + challenge_pick(seed, round_no, 0, 9)
    d2 = challenge_pick(seed, round_no, 1, 10)
    d3 = challenge_pick(seed, round_no, 2, 10)
    if round_no <= 3 {
        mult = challenge_pick(seed, round_no, 3, 5)
        words = ["bands4", color_name(d1), color_name(d2), color_name(mult), "gold"]
        { prompt: "4-band ${color_name(d1)} ${color_name(d2)} ${color_name(mult)} gold", target: bands(init(0), words, 4).milliohms }
    } else if round_no <= 6 {
        mult = challenge_pick(seed, round_no, 3, 4)
        words = ["bands5", color_name(d1), color_name(d2), color_name(d3), color_name(mult), "brown"]
        { prompt: "5-band ${color_name(d1)} ${color_name(d2)} ${color_name(d3)} ${color_name(mult)} brown", target: bands(init(0), words, 5).milliohms }
    } else if round_no % 2 == 1 {
        exp = challenge_pick(seed, round_no, 3, 6)
        code = "${d1.to_str()}${d2.to_str()}${exp.to_str()}"
        { prompt: "SMD code ${code}", target: smd(init(0), ["smd", code]).milliohms }
    } else {
        index = 1 + challenge_pick(seed, round_no, 4, 96)
        letter = eia_letter(challenge_pick(seed, round_no, 5, 6))
        code = if index < 10 { "0${index.to_str()}${letter}" } else { "${index.to_str()}${letter}" }
        { prompt: "EIA-96 code ${code}", target: eia96(init(0), ["eia96", code]).milliohms }
    }
}

## Plain natural number for seeds/snapshots; 999999999 means unparseable.
parse_nat : Str -> U64
parse_nat = |text| {
    parsed = List.fold(Str.to_utf8(text), { value: 0, ok: Bool.True, count: 0 }, |acc, b| {
        if b < 48 or b > 57 or acc.value > 100000000 {
            { ..acc, ok: Bool.False }
        } else {
            { value: acc.value * 10 + (b - 48).to_u64(), ok: acc.ok, count: acc.count + 1 }
        }
    })
    if parsed.ok and parsed.count > 0 { parsed.value } else { 999999999 }
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, index| List.get(bytes, index) ?? 0

ends_with_bytes : List(U8), List(U8) -> Bool
ends_with_bytes = |bytes, suffix| {
    if List.len(bytes) < List.len(suffix) {
        Bool.False
    } else {
        offset = List.len(bytes) - List.len(suffix)
        checked = List.fold(suffix, { index: 0, ok: Bool.True }, |acc, b| {
            { index: acc.index + 1, ok: acc.ok and byte_at(bytes, offset + acc.index) == b }
        })
        checked.ok
    }
}

## Lowercase, drop spaces/commas: "4.7 K ohm" and "4.7kohm" meet here.
answer_bytes : Str -> List(U8)
answer_bytes = |text| List.fold(Str.to_utf8(text), [], |acc, b| {
    if b == 32 or b == 44 {
        acc
    } else if b >= 65 and b <= 90 {
        List.append(acc, b + 32)
    } else {
        List.append(acc, b)
    }
})

## Strip an ohm/Ω suffix, folding meg/megaohm spellings down to "m".
strip_answer_suffix : List(U8) -> List(U8)
strip_answer_suffix = |bytes| {
    len = List.len(bytes)
    if ends_with_bytes(bytes, Str.to_utf8("megaohms")) {
        List.append(List.sublist(bytes, { start: 0, len: len - 8 }), 109)
    } else if ends_with_bytes(bytes, Str.to_utf8("megaohm")) {
        List.append(List.sublist(bytes, { start: 0, len: len - 7 }), 109)
    } else if ends_with_bytes(bytes, Str.to_utf8("megohm")) {
        List.append(List.sublist(bytes, { start: 0, len: len - 6 }), 109)
    } else if ends_with_bytes(bytes, Str.to_utf8("meg")) {
        List.append(List.sublist(bytes, { start: 0, len: len - 3 }), 109)
    } else if ends_with_bytes(bytes, Str.to_utf8("ohms")) {
        List.sublist(bytes, { start: 0, len: len - 4 })
    } else if ends_with_bytes(bytes, Str.to_utf8("ohm")) {
        List.sublist(bytes, { start: 0, len: len - 3 })
    } else if ends_with_bytes(bytes, [206, 169]) {
        List.sublist(bytes, { start: 0, len: len - 2 })
    } else {
        bytes
    }
}

## Tolerant answer in milliohms: 4700, 4700 ohm, 4700Ω, 4.7k, 4k7,
## 1M, 2.3meg all parse; 0 means unparseable. k/K is kilo, M/m mega.
parse_answer : Str -> U64
parse_answer = |text| {
    bytes = strip_answer_suffix(answer_bytes(text))
    len = List.len(bytes)
    parsed = List.fold(bytes, { digits: [], mult: 1, ok: Bool.True, index: 0 }, |acc, b| {
        next_index = acc.index + 1
        if b == 107 or b == 109 {
            mult = if b == 107 { 1000 } else { 1000000 }
            if acc.mult != 1 {
                { ..acc, ok: Bool.False, index: next_index }
            } else if next_index < len {
                { digits: List.append(acc.digits, 46), mult, ok: acc.ok, index: next_index }
            } else {
                { ..acc, mult, index: next_index }
            }
        } else if (b >= 48 and b <= 57) or b == 46 {
            { ..acc, digits: List.append(acc.digits, b), index: next_index }
        } else {
            { ..acc, ok: Bool.False, index: next_index }
        }
    })
    value = parse_ohms(Str.from_utf8_lossy(parsed.digits))
    if !parsed.ok or value == 0 or value > 1000000000000 / parsed.mult {
        0
    } else {
        value * parsed.mult
    }
}

start_challenge : Model, U64 -> Model
start_challenge = |model, seed| {
    question = challenge_question(seed, 1)
    { ..model, mode: 1, score: 0, lives: 3, streak: 0, round_no: 1, seed, target: question.target, prompt: question.prompt, hinted: Bool.False, ok: Bool.True, message: "Challenge started (seed ${seed.to_str()})! Decode ${question.prompt}. Answer like answer 4.7k — hint costs 25 points, next skips." }
}

challenge_cmd : Model, List(Str) -> Model
challenge_cmd = |model, words| {
    if List.len(words) == 1 {
        start_challenge(model, if model.seed == 0 { 1 } else { model.seed + 1 })
    } else if List.len(words) == 2 {
        seed = parse_nat(Commands.arg(words, 1))
        if seed == 0 or seed > 100000000 {
            Commands.fail(model, "Enter challenge or challenge <seed>, like challenge 42.")
        } else {
            start_challenge(model, seed)
        }
    } else {
        Commands.fail(model, "Enter challenge or challenge <seed>, like challenge 42.")
    }
}

finish_challenge : Model, Str -> Model
finish_challenge = |model, prefix| {
    won = model.score >= challenge_goal
    mode = if won { 2 } else { 3 }
    verdict = if won { "You win! 🏆" } else { "Game over." }
    { ..model, mode, target: 0, prompt: "", ok: Bool.True, message: "${prefix} ${verdict} Final score ${model.score.to_str()} / goal ${challenge_goal.to_str()}. Type restart to retry seed ${model.seed.to_str()}, or next for a new seed." }
}

advance_challenge : Model, Str -> Model
advance_challenge = |model, prefix| {
    if model.round_no >= challenge_rounds {
        finish_challenge(model, prefix)
    } else {
        round_no = model.round_no + 1
        question = challenge_question(model.seed, round_no)
        { ..model, round_no, target: question.target, prompt: question.prompt, hinted: Bool.False, ok: Bool.True, message: "${prefix} Round ${round_no.to_str()} of ${challenge_rounds.to_str()} (level ${challenge_level(round_no).to_str()}): decode ${question.prompt}." }
    }
}

answer_cmd : Model, List(Str) -> Model
answer_cmd = |model, words| {
    if model.mode != 1 {
        Commands.fail(model, "No challenge is running. Type challenge to start one.")
    } else {
        text = List.fold(words, { index: 0, text: "" }, |acc, word| {
            if acc.index == 0 {
                { index: 1, text: "" }
            } else {
                { index: acc.index + 1, text: "${acc.text} ${word}" }
            }
        }).text
        guess = parse_answer(text)
        if guess == 0 {
            Commands.fail(model, "Enter a resistance like answer 4700, answer 4.7k, answer 1M or answer 4700 ohm.")
        } else if guess == model.target {
            bonus = if model.streak > 5 { 50 } else { model.streak * 10 }
            points = 50 + challenge_level(model.round_no) * 50 + bonus
            scored = { ..model, score: model.score + points, streak: model.streak + 1 }
            advance_challenge(scored, "Correct! +${points.to_str()} points (score ${scored.score.to_str()}).")
        } else {
            lives = model.lives - 1
            hurt = { ..model, lives, streak: 0 }
            if lives == 0 {
                { ..hurt, mode: 3, target: 0, prompt: "", ok: Bool.False, message: "Wrong — out of lives! The answer was ${ohms(model.target)} Ω. Final score ${model.score.to_str()} / goal ${challenge_goal.to_str()}. Type restart to retry, or next for a new seed." }
            } else {
                life_word = if lives == 1 { "life" } else { "lives" }
                warning = if lives == 1 { " ⚠ Danger: 1 life left!" } else { "" }
                Commands.fail(hurt, "Wrong — ${lives.to_str()} ${life_word} left.${warning} Decode ${model.prompt}.")
            }
        }
    }
}

## Decade floor of the target in ohms, for hints that narrow without telling.
hint_range : U64 -> U64
hint_range = |milliohms| {
    value = milliohms / 1000
    if value >= 1000000 {
        1000000
    } else if value >= 100000 {
        100000
    } else if value >= 10000 {
        10000
    } else if value >= 1000 {
        1000
    } else if value >= 100 {
        100
    } else if value >= 10 {
        10
    } else {
        1
    }
}

hint_text : Model, Str -> Str
hint_text = |model, prefix| {
    low = hint_range(model.target)
    tip = match challenge_level(model.round_no) {
        1 => "the first two bands are digits, the third multiplies"
        2 => "the first three bands are digits, the fourth multiplies"
        _ => "SMD is two digits then a power of ten; EIA-96 is a table index then a letter scale"
    }
    "${prefix} the answer is between ${low.to_str()} Ω and ${(low * 10 - 1).to_str()} Ω; ${tip}. Decode ${model.prompt}."
}

hint_cmd : Model -> Model
hint_cmd = |model| {
    if model.mode != 1 {
        Commands.fail(model, "No challenge is running. Type challenge to start one.")
    } else if model.hinted {
        { ..model, ok: Bool.True, message: hint_text(model, "Hint already paid for:") }
    } else {
        score = if model.score >= 25 { model.score - 25 } else { 0 }
        charged = { ..model, score, hinted: Bool.True }
        { ..charged, ok: Bool.True, message: hint_text(charged, "Hint (-25 points, score ${score.to_str()}):") }
    }
}

next_cmd : Model -> Model
next_cmd = |model| {
    if model.mode == 1 {
        advance_challenge({ ..model, streak: 0 }, "Skipped — the answer was ${ohms(model.target)} Ω.")
    } else if model.mode == 2 or model.mode == 3 {
        start_challenge(model, model.seed + 1)
    } else {
        Commands.fail(model, "No challenge is running. Type challenge to start one.")
    }
}

restart_cmd : Model -> Model
restart_cmd = |model| start_challenge(model, if model.seed == 0 { 1 } else { model.seed })

## Snapshot form for challenge state (see snapshot below): numeric state
## then the saved decode command, replayed so milliohms/tol/tempco match.
## Prompt/target are re-derived from seed+round_no, never stored.
restore_challenge : Model, List(Str) -> Model
restore_challenge = |model, words| {
    seed = parse_nat(Commands.arg(words, 1))
    round_no = parse_nat(Commands.arg(words, 2))
    score = parse_nat(Commands.arg(words, 3))
    lives = parse_nat(Commands.arg(words, 4))
    streak = parse_nat(Commands.arg(words, 5))
    mode = parse_nat(Commands.arg(words, 6))
    hinted = parse_nat(Commands.arg(words, 7))
    saved = List.fold(words, { index: 0, text: "" }, |acc, word| {
        if acc.index < 8 {
            { index: acc.index + 1, text: "" }
        } else if acc.text == "" {
            { index: acc.index + 1, text: word }
        } else {
            { index: acc.index + 1, text: "${acc.text} ${word}" }
        }
    }).text
    valid = seed >= 1 and seed <= 100000000 and round_no >= 1 and round_no <= challenge_rounds and score <= 100000 and lives <= 3 and streak <= challenge_rounds and mode >= 1 and mode <= 3 and hinted <= 1 and (mode != 1 or lives >= 1)
    if !valid {
        Commands.fail(model, "That challenge snapshot is not valid.")
    } else {
        base = if saved == "" { init(0) } else { update(init(0), 1, saved) }
        if !base.ok {
            Commands.fail(model, "That challenge snapshot is not valid.")
        } else {
            question = challenge_question(seed, round_no)
            prompt = if mode == 1 { question.prompt } else { "" }
            target = if mode == 1 { question.target } else { 0 }
            message = if mode == 1 {
                "Challenge restored. Decode ${question.prompt}."
            } else if mode == 2 {
                "Challenge restored: you won with ${score.to_str()} points! Type restart or next."
            } else {
                "Challenge restored: game over with ${score.to_str()} points. Type restart or next."
            }
            { ..base, mode, score, lives, streak, round_no, seed, target, prompt, hinted: hinted == 1, ok: Bool.True, message }
        }
    }
}

## Test driver: answer every round exactly, through the public commands.
challenge_play_perfect : U64 -> Model
challenge_play_perfect = |seed| List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], update(init(0), 1, "challenge ${seed.to_str()}"), |model, _round| update(model, 1, "answer ${ohms(model.target)}"))

apply : Model, List(Str) -> Model
apply = |model, words| match Commands.arg(words, 0) {
    "bands4" => bands(model, words, 4)
    "bands5" => bands(model, words, 5)
    "bands6" => bands(model, words, 6)
    "smd" => smd(model, words)
    "eia96" => eia96(model, words)
    "encode" => encode(model, words)
    "challenge" => challenge_cmd(model, words)
    "answer" => answer_cmd(model, words)
    "guess" => answer_cmd(model, words)
    "hint" => hint_cmd(model)
    "next" => next_cmd(model)
    "restart" => restart_cmd(model)
    "challenge-state" => restore_challenge(model, words)
    _ => Commands.fail(model, "Try bands4 yellow violet red gold, smd 473, eia96 01B, encode 4700 or challenge. Enter help for the colour list.")
}

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the status line, so the snapshot keeps it.
snapshot : Model -> Str
snapshot = |snap_model| Panel.with_status(snapshot_body(snap_model), snap_model.message, snap_model.ok)

restore : Str -> Model
restore = |snap_text| {
    snap_parts = Panel.split_status(snap_text)
    snap_restored = restore_body(snap_parts.body)
    if snap_parts.has_status and snapshot_body(snap_restored) == snap_parts.body {
        { ..snap_restored, message: snap_parts.message, ok: snap_parts.ok }
    } else {
        snap_restored
    }
}

## Snapshot the canonical command, never a derived band list for encodes:
## for an encode the saved text is the band command it produced. With no
## challenge running that is the whole snapshot, exactly as before, so
## legacy snapshots restore unchanged; a challenge adds its numeric state
## ahead of the same saved command (aliases like guess are never stored).
snapshot_body : Model -> Str
snapshot_body = |model| {
    if model.mode == 0 {
        model.saved
    } else {
        hinted = if model.hinted { "1" } else { "0" }
        state = "challenge-state ${model.seed.to_str()} ${model.round_no.to_str()} ${model.score.to_str()} ${model.lives.to_str()} ${model.streak.to_str()} ${model.mode.to_str()} ${hinted}"
        if model.saved == "" { state } else { "${state} ${model.saved}" }
    }
}

restore_body : Str -> Model
restore_body = |text| if text == "" { init(0) } else { update(init(0), 1, text) }

## Oracles: standard colour codes, EIA-96 table edges and round trips.
expect lines(example(init(0))) == ["Resistance: 4700 Ω", "Tolerance: ±5%"]
expect lines(update(init(0), 1, "bands4 brown black red gold")) == ["Resistance: 1000 Ω", "Tolerance: ±5%"]
expect lines(update(init(0), 1, "bands4 red red silver silver")) == ["Resistance: 0.22 Ω", "Tolerance: ±10%"]
expect lines(update(init(0), 1, "bands5 brown black black brown brown")) == ["Resistance: 1000 Ω", "Tolerance: ±1%"]
expect lines(update(init(0), 1, "bands6 orange orange black black brown red")) == ["Resistance: 330 Ω", "Tolerance: ±1%", "Tempco: 50 ppm/K"]
expect lines(update(init(0), 1, "smd 473")) == ["Resistance: 47000 Ω", "Tolerance: ±5%"]
expect lines(update(init(0), 1, "smd 100")) == ["Resistance: 10 Ω", "Tolerance: ±5%"]
expect lines(update(init(0), 1, "eia96 01A")) == ["Resistance: 100 Ω", "Tolerance: ±1%"]
expect lines(update(init(0), 1, "eia96 96F")) == ["Resistance: 97600000 Ω", "Tolerance: ±1%"]
expect lines(update(init(0), 1, "eia96 68X")) == ["Resistance: 49.9 Ω", "Tolerance: ±1%"]
expect update(init(0), 1, "encode 4700").saved == "bands4 yellow violet red gold"
expect update(init(0), 1, "encode 4.7").saved == "bands4 yellow violet gold gold"
expect update(init(0), 1, "encode 0.22").saved == "bands4 red red silver gold"
expect !update(init(0), 1, "bands4 yellow violet pink gold").ok
expect !update(init(0), 1, "bands4 yellow violet red").ok
expect !update(init(0), 1, "smd 47").ok
expect !update(init(0), 1, "eia96 97A").ok
expect !update(init(0), 1, "eia96 01G").ok
expect !update(init(0), 1, "encode 473").ok
expect !update(init(0), 1, "encode 0").ok
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect Str.contains(view(example(init(0))), "Resistor Code")

## Challenge: seeded determinism, tolerant answers, hint/next, win/lose,
## restart after the end, and snapshot restore (legacy and challenge).
expect update(init(0), 1, "challenge 1").prompt == "4-band blue orange brown gold"
expect update(init(0), 1, "challenge 1").target == 630000
expect Str.contains(view(update(init(0), 1, "challenge 1")), "[Challenge] [Hint] [Next] [Help]")
expect Str.contains(view(update(init(0), 1, "challenge 1")), "Score: 0 / Goal: 600  Streak: 0  Level: 1  Round: 1/9  Lives: 3")
expect parse_answer("4700") == 4700000
expect parse_answer("4700 ohm") == 4700000
expect parse_answer("4700Ω") == 4700000
expect parse_answer("4.7k") == 4700000
expect parse_answer("4k7") == 4700000
expect parse_answer("4.7 kohm") == 4700000
expect parse_answer("1M") == 1000000000
expect parse_answer("2.3meg") == 2300000000
expect parse_answer("banana") == 0
expect update(update(init(0), 1, "challenge 1"), 1, "guess 0.63k").round_no == 2
expect update(update(init(0), 1, "challenge 1"), 1, "answer 630 ohm").score == 100
expect !update(update(init(0), 1, "challenge 1"), 1, "answer banana").ok
expect update(update(init(0), 1, "challenge 1"), 1, "answer banana").lives == 3
expect update(update(update(init(0), 1, "challenge 1"), 1, "answer 630"), 1, "hint").score == 75
expect update(update(update(update(init(0), 1, "challenge 1"), 1, "answer 630"), 1, "hint"), 1, "hint").score == 75
expect update(update(init(0), 1, "challenge 1"), 1, "hint").score == 0
expect update(update(update(init(0), 1, "challenge 1"), 1, "next"), 1, "next").round_no == 3
expect Str.contains(update(update(update(update(init(0), 1, "challenge 1"), 1, "next"), 1, "next"), 1, "next").prompt, "5-band")
expect Str.contains(List.fold([1, 2, 3, 4, 5, 6], update(init(0), 1, "challenge 1"), |model, _round| update(model, 1, "next")).prompt, "SMD code")
expect Str.contains(List.fold([1, 2, 3, 4, 5, 6, 7], update(init(0), 1, "challenge 1"), |model, _round| update(model, 1, "next")).prompt, "EIA-96 code")
expect List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], update(init(0), 1, "challenge 1"), |model, _round| update(model, 1, "next")).mode == 3
expect challenge_play_perfect(1).mode == 2
expect challenge_play_perfect(1).score == 1650
expect challenge_play_perfect(1).streak == 9
expect update(challenge_play_perfect(1), 1, "next").seed == 2
expect update(challenge_play_perfect(1), 1, "next").mode == 1
expect update(challenge_play_perfect(1), 1, "restart").seed == 1
expect update(challenge_play_perfect(1), 1, "restart").round_no == 1
expect update(update(init(0), 1, "challenge 1"), 1, "answer 1").lives == 2
expect Str.contains(view(update(update(update(init(0), 1, "challenge 1"), 1, "answer 1"), 1, "answer 1")), "Danger: 1 life left")
expect update(update(update(update(init(0), 1, "challenge 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1").mode == 3
expect update(update(update(update(update(init(0), 1, "challenge 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "restart").lives == 3
expect update(update(update(update(update(init(0), 1, "challenge 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "next").prompt == "4-band red red orange gold"
expect restore_body("") == init(0)
expect restore_body("bands4 yellow violet red gold") == example(init(0))
expect snapshot_body(example(init(0))) == "bands4 yellow violet red gold"
expect snapshot_body(update(update(update(init(0), 1, "challenge 1"), 1, "answer 630"), 1, "bands4 yellow violet red gold")) == "challenge-state 1 2 100 3 1 1 0 bands4 yellow violet red gold"
expect restore_body("challenge-state 1 2 100 3 1 1 0 bands4 yellow violet red gold").score == 100
expect restore_body("challenge-state 1 2 100 3 1 1 0 bands4 yellow violet red gold").prompt == update(update(init(0), 1, "challenge 1"), 1, "answer 630").prompt
expect restore_body("challenge-state 1 2 100 3 1 1 0 bands4 yellow violet red gold").saved == "bands4 yellow violet red gold"
expect restore_body(snapshot_body(challenge_play_perfect(1))).mode == 2
expect restore_body(snapshot_body(challenge_play_perfect(1))).score == 1650
expect update(update(update(init(0), 1, "challenge 1"), 1, "answer 630"), 1, "bands4 yellow violet red gold").mode == 1
expect update(update(update(init(0), 1, "challenge 1"), 1, "answer 630"), 1, "bands4 yellow violet red gold").saved == "bands4 yellow violet red gold"
expect update(update(update(init(0), 1, "challenge 1"), 1, "answer 630"), 1, "bands4 yellow violet red gold").score == 100
expect challenge_play_perfect(1).saved == ""
expect snapshot_body(challenge_play_perfect(1)) == "challenge-state 1 9 1650 3 9 2 0"
expect challenge_play_perfect(1).seed == 1
expect challenge_play_perfect(1).round_no == 9
expect challenge_play_perfect(1).lives == 3
expect challenge_play_perfect(1).streak == 9
expect !challenge_play_perfect(1).hinted
expect Str.starts_with(snapshot_body(challenge_play_perfect(1)), "challenge-state ")
expect Str.contains(snapshot_body(challenge_play_perfect(1)), "1650")
