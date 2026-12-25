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
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

## Button row for default-controls; appended to the view text only, so
## lines/records (and the decoder's exact line oracles) are unchanged.
buttons = "[Challenge] [Hint] [Next] [Help] [Reset]"

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| "${Panel.with_help(panel(model), "Try an example")}\n${buttons}"

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n${buttons}"

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Decode a capacitor code with cap, an inductor code with ind, or type challenge to play. ${help}", { reset: init, example, apply })

## The decoded base value is picofarads for a capacitor and microhenries
## for an inductor; both are exact integers for a three-digit code.
## Challenge fields: phase is "idle", "playing", "won" or "lost"; cleared
## counts rounds cleared (the live round is cleared + 1); q_* is the live
## question (q_base in pF or uH, q_tol the tolerance letter or "").
Model : {
    is_ind : Bool,
    code : Str,
    base : U64,
    tol : Str,
    has_value : Bool,
    seed : U64,
    phase : Str,
    cleared : U64,
    score : U64,
    strikes : U64,
    hinted : Bool,
    q_ind : Bool,
    q_code : Str,
    q_base : U64,
    q_tol : Str,
    message : Str,
    ok : Bool,
}

title = "Capacitor and Inductor Code Decoder"
app_id = "capacitor-code"
help = "Enter a three-digit code to decode (try cap 104K), or type challenge to play the arcade decoder."

init : U64 -> Model
init = |seed| {
    is_ind: Bool.False,
    code: "",
    base: 0,
    tol: "",
    has_value: Bool.False,
    seed: seed % 100000,
    phase: "idle",
    cleared: 0,
    score: 0,
    strikes: 0,
    hinted: Bool.False,
    q_ind: Bool.False,
    q_code: "",
    q_base: 0,
    q_tol: "",
    message: help,
    ok: Bool.True,
}

example : Model -> Model
example = |model| apply(model, ["cap", "104K"])

pow10 : U64 -> U64
pow10 = |n| if n == 0 { 1 } else { 10 * pow10(n - 1) }

## Tolerance letters per the EIA code: F/G/J/K/M are percent values,
## Z is the asymmetric +80/-20 percent marking.
tolerance : Str -> Str
tolerance = |letter| match letter {
    "F" => "+/-1%"
    "G" => "+/-2%"
    "J" => "+/-5%"
    "K" => "+/-10%"
    "M" => "+/-20%"
    "Z" => "+80%/-20%"
    _ => ""
}

## Parse exactly three digits plus one optional tolerance letter.
parse_code : Str -> Try({ mantissa : U64, mult : U64, tol : Str }, Str)
parse_code = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len != 3 and len != 4 {
        Err("BAD")
    } else if !List.all(List.take_first(bytes, 3), |b| b >= 48 and b <= 57) {
        Err("BAD")
    } else {
        digits = List.take_first(bytes, 3)
        first = ((List.get(digits, 0) ?? 48) - 48).to_u64()
        second = ((List.get(digits, 1) ?? 48) - 48).to_u64()
        mult = ((List.get(digits, 2) ?? 48) - 48).to_u64()
        tol = if len == 4 {
            letter = Str.from_utf8_lossy([(List.get(bytes, 3) ?? 0)])
            tolerance(letter)
        } else {
            ""
        }
        if len == 4 and tol == "" {
            Err("BAD")
        } else {
            Ok({ mantissa: first * 10 + second, mult, tol })
        }
    }
}

cap_unit : U64 -> Str
cap_unit = |pf| {
    if pf >= 1000000 and pf % 1000000 == 0 {
        "${(pf / 1000000).to_str()} uF"
    } else if pf >= 1000 and pf % 1000 == 0 {
        "${(pf / 1000).to_str()} nF"
    } else {
        "${pf.to_str()} pF"
    }
}

ind_unit : U64 -> Str
ind_unit = |uh| {
    if uh >= 1000 and uh % 1000 == 0 {
        "${(uh / 1000).to_str()} mH"
    } else {
        "${uh.to_str()} uH"
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| match Commands.arg(words, 0) {
    "cap" => decode(model, words, Bool.False)
    "ind" => decode(model, words, Bool.True)
    "challenge" => start_challenge(model, words)
    "answer" => answer(model, words)
    "hint" => hint(model, words)
    "next" => next_run(model, words)
    _ => { ..model, ok: Bool.False, message: "Try cap 104K, ind 221, or challenge." }
}

decode : Model, List(Str), Bool -> Model
decode = |model, words, is_ind| {
    if model.phase == "playing" {
        ## No looking the answer up mid-run; reset abandons the run.
        { ..model, ok: Bool.False, message: "Challenge in progress - answer, hint, or reset to abandon the run." }
    } else if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Try cap 104K or ind 221." }
    } else {
        code = Commands.arg(words, 1)
        match parse_code(code) {
            Err(_) => { ..model, ok: Bool.False, message: "Enter exactly three digits plus an optional tolerance letter (F, G, J, K, M or Z), e.g. cap 104K." }
            Ok(parsed) => {
                base = parsed.mantissa * pow10(parsed.mult)
                label = if is_ind { "Inductor ${code}" } else { "Capacitor ${code}" }
                value = if is_ind { ind_unit(base) } else { cap_unit(base) }
                ## Decoding leaves any finished run behind; the seed is kept
                ## so a later challenge replays the same run.
                {
                    ..model,
                    is_ind,
                    code,
                    base,
                    tol: parsed.tol,
                    has_value: Bool.True,
                    phase: "idle",
                    cleared: 0,
                    score: 0,
                    strikes: 0,
                    hinted: Bool.False,
                    q_ind: Bool.False,
                    q_code: "",
                    q_base: 0,
                    q_tol: "",
                    ok: Bool.True,
                    message: "${label} is ${value}.",
                }
            }
        }
    }
}

## --- Arcade challenge ---------------------------------------------------
## Eight escalating rounds from a deterministic seed: plain capacitors,
## then tolerance letters that must be named, then inductors, then big
## values. Correct answers score 100 + 50 per round past the first, plus
## a 50 tolerance bonus when the code carries a letter; clearing round 8
## adds a 250 win bonus. A hint costs 30 (score floors at 0, once per
## round). A wrong value - or a right value with a wrong/missing/unneeded
## tolerance letter - is a strike and the same code is asked again; three
## strikes lose. Malformed answers cost nothing. Integer math only.
##
## Accepted answers (value, then the tolerance letter as its own word
## when the code shows one): a plain number in the base unit shown in
## the view (pF for capacitors, uH for inductors), or a number with a
## unit attached or spaced - pF/nF/uF for capacitors, uH/mH for
## inductors, lowercase pf/nf/uf/uh/mh also accepted. Decimals are
## exact: 0.1uF and 100nF and 100000 all answer a 104 capacitor.

## Plain natural number, at most 9 digits; 999999999 if unparseable
## (every caller range-checks, so the sentinel always fails).
parse_nat : Str -> U64
parse_nat = |text| {
    bytes = Str.to_utf8(text)
    parsed = List.fold(bytes, { value: 0, ok: Bool.True }, |acc, b| {
        if !acc.ok or b < 48 or b > 57 {
            { ..acc, ok: Bool.False }
        } else {
            { value: acc.value * 10 + (b - 48).to_u64(), ok: Bool.True }
        }
    })
    if !parsed.ok or List.len(bytes) == 0 or List.len(bytes) > 9 {
        999999999
    } else {
        parsed.value
    }
}

## Round shape: kind, multiplier-digit range, tolerance letter or not.
round_spec : U64 -> { is_ind : Bool, mult_base : U64, mult_span : U64, has_tol : Bool }
round_spec = |round| match round {
    1 => { is_ind: Bool.False, mult_base: 1, mult_span: 3, has_tol: Bool.False }
    2 => { is_ind: Bool.False, mult_base: 2, mult_span: 3, has_tol: Bool.False }
    3 => { is_ind: Bool.False, mult_base: 3, mult_span: 3, has_tol: Bool.True }
    4 => { is_ind: Bool.False, mult_base: 2, mult_span: 4, has_tol: Bool.True }
    5 => { is_ind: Bool.True, mult_base: 0, mult_span: 3, has_tol: Bool.False }
    6 => { is_ind: Bool.True, mult_base: 1, mult_span: 3, has_tol: Bool.True }
    7 => { is_ind: Bool.False, mult_base: 4, mult_span: 3, has_tol: Bool.True }
    _ => { is_ind: Bool.True, mult_base: 2, mult_span: 3, has_tol: Bool.True }
}

## Deterministic question for a seed and round (1-8). Seed 0 asks
## 101, 274, 684J, 184J, 470, 121M, 336M, 823F.
question : U64, U64 -> { is_ind : Bool, code : Str, base : U64, tol : Str }
question = |seed, round| {
    spec = round_spec(round)
    hash = seed * 37 + round * 101 + 7
    mantissas = [10, 12, 15, 18, 22, 27, 33, 39, 47, 56, 68, 82]
    letters = ["F", "G", "J", "K", "M"]
    mantissa = List.get(mantissas, hash % 12) ?? 10
    mult = spec.mult_base + ((hash / 12) % 12) % spec.mult_span
    tol = if spec.has_tol { List.get(letters, (hash / 144) % 5) ?? "K" } else { "" }
    {
        is_ind: spec.is_ind,
        code: "${mantissa.to_str()}${mult.to_str()}${tol}",
        base: mantissa * pow10(mult),
        tol,
    }
}

ask : Model, U64 -> Model
ask = |model, round| {
    q = question(model.seed, round)
    { ..model, q_ind: q.is_ind, q_code: q.code, q_base: q.base, q_tol: q.tol, hinted: Bool.False }
}

start_run : U64 -> Model
start_run = |seed| {
    fresh = { ..init(seed), phase: "playing", message: "Challenge started (seed ${seed.to_str()}) - clear 8 rounds; 3 strikes and you're out!" }
    ask(fresh, 1)
}

start_challenge : Model, List(Str) -> Model
start_challenge = |model, words| {
    if List.len(words) == 1 {
        start_run(model.seed)
    } else if List.len(words) == 2 and parse_nat(Commands.arg(words, 1)) <= 99999 {
        start_run(parse_nat(Commands.arg(words, 1)))
    } else {
        { ..model, ok: Bool.False, message: "Try challenge, or challenge 7 to pick a seed (0-99999)." }
    }
}

next_run : Model, List(Str) -> Model
next_run = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Try next after a win or loss." }
    } else if model.phase == "won" or model.phase == "lost" {
        start_run((model.seed + 1) % 100000)
    } else {
        { ..model, ok: Bool.False, message: "Next is for after a win or loss - type challenge to start a run." }
    }
}

base_unit : Model -> Str
base_unit = |model| if model.q_ind { "uH" } else { "pF" }

hint_text : Model -> Str
hint_text = |model| {
    mult = ((List.get(Str.to_utf8(model.q_code), 2) ?? 48) - 48).to_u64()
    "Hint: the third digit ${mult.to_str()} means multiply the mantissa by 10^${mult.to_str()} ${base_unit(model)}."
}

hint : Model, List(Str) -> Model
hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Try hint during a challenge round." }
    } else if model.phase != "playing" {
        { ..model, ok: Bool.False, message: "No challenge in progress - type challenge to start." }
    } else if model.hinted {
        { ..model, ok: Bool.True, message: "${hint_text(model)} (already paid for this round)" }
    } else {
        score = if model.score >= 30 { model.score - 30 } else { 0 }
        { ..model, score, hinted: Bool.True, ok: Bool.True, message: "${hint_text(model)} (cost 30 pts)" }
    }
}

## Exact decimal number: scaled integer plus fraction-digit count.
## At most 9 digits total and 6 fraction digits, digit before any dot.
parse_number : Str -> Try({ scaled : U64, frac : U64 }, Str)
parse_number = |text| {
    parsed = List.fold(Str.to_utf8(text), { scaled: 0, frac: 0, whole: 0.U64, dot: Bool.False, ok: Bool.True }, |acc, b| {
        if !acc.ok {
            acc
        } else if b == 46 and !acc.dot and acc.whole > 0 {
            { ..acc, dot: Bool.True }
        } else if b < 48 or b > 57 or acc.whole + acc.frac >= 9 or (acc.dot and acc.frac >= 6) {
            { ..acc, ok: Bool.False }
        } else if acc.dot {
            { ..acc, scaled: acc.scaled * 10 + (b - 48).to_u64(), frac: acc.frac + 1 }
        } else {
            { ..acc, scaled: acc.scaled * 10 + (b - 48).to_u64(), whole: acc.whole + 1 }
        }
    })
    if !parsed.ok or parsed.whole == 0 or (parsed.dot and parsed.frac == 0) {
        Err("BAD")
    } else {
        Ok({ scaled: parsed.scaled, frac: parsed.frac })
    }
}

unit_factor : Bool, Str -> Try(U64, Str)
unit_factor = |is_ind, unit| {
    if !is_ind and (unit == "pF" or unit == "pf") {
        Ok(1)
    } else if !is_ind and (unit == "nF" or unit == "nf") {
        Ok(1000)
    } else if !is_ind and (unit == "uF" or unit == "uf") {
        Ok(1000000)
    } else if is_ind and (unit == "uH" or unit == "uh") {
        Ok(1)
    } else if is_ind and (unit == "mH" or unit == "mh") {
        Ok(1000)
    } else {
        Err("BAD")
    }
}

## Index of the first byte that is not part of a number (digit or dot).
unit_start : List(U8), U64 -> U64
unit_start = |bytes, i| {
    if i >= List.len(bytes) {
        i
    } else {
        b = List.get(bytes, i) ?? 0
        if (b >= 48 and b <= 57) or b == 46 {
            unit_start(bytes, i + 1)
        } else {
            i
        }
    }
}

## Value tokens are one glued token (100nF, 0.1uF, plain 100000) or a
## number plus a spaced unit (100 nF). Result is in the base unit.
parse_value : Bool, List(Str) -> Try(U64, Str)
parse_value = |is_ind, tokens| {
    parts = if List.len(tokens) == 1 {
        token = Commands.arg(tokens, 0)
        bytes = Str.to_utf8(token)
        split = unit_start(bytes, 0)
        {
            num: Str.from_utf8_lossy(List.sublist(bytes, { start: 0, len: split })),
            unit: Str.from_utf8_lossy(List.drop_first(bytes, split)),
        }
    } else if List.len(tokens) == 2 {
        { num: Commands.arg(tokens, 0), unit: Commands.arg(tokens, 1) }
    } else {
        { num: "", unit: "?" }
    }
    match parse_number(parts.num) {
        Err(_) => Err("BAD")
        Ok(number) => {
            factor = if parts.unit == "" { Ok(1) } else { unit_factor(is_ind, parts.unit) }
            match factor {
                Err(_) => Err("BAD")
                Ok(scale) => {
                    scaled = number.scaled * scale
                    denom = pow10(number.frac)
                    if scaled % denom != 0 {
                        Err("BAD")
                    } else {
                        Ok(scaled / denom)
                    }
                }
            }
        }
    }
}

## Full answer: value tokens plus an optional trailing tolerance letter
## as its own word (answer 100nF K). The letter is judged against the
## code's marking, so it is required exactly when the code shows one.
parse_answer : Bool, List(Str) -> Try({ value : U64, tol : Str }, Str)
parse_answer = |is_ind, tokens| {
    count = List.len(tokens)
    last = Commands.arg(tokens, if count == 0 { 0 } else { count - 1 })
    has_tol = count >= 2 and tolerance(last) != ""
    value_tokens = if has_tol { List.take_first(tokens, count - 1) } else { tokens }
    match parse_value(is_ind, value_tokens) {
        Err(_) => Err("BAD")
        Ok(value) => Ok({ value, tol: if has_tol { last } else { "" } })
    }
}

answer_format : Model -> Str
answer_format = |model| {
    if model.q_ind {
        "Answer in uH: answer 220, answer 220uH, answer 220 uH or answer 0.22mH - plus the tolerance letter as its own word when the code shows one."
    } else {
        "Answer in pF: answer 100000, answer 100nF, answer 100 nF or answer 0.1uF - plus the tolerance letter as its own word when the code shows one."
    }
}

answer : Model, List(Str) -> Model
answer = |model, words| {
    if model.phase != "playing" {
        { ..model, ok: Bool.False, message: "No challenge in progress - type challenge to start." }
    } else {
        match parse_answer(model.q_ind, List.drop_first(words, 1)) {
            Err(_) => { ..model, ok: Bool.False, message: "That answer does not parse - no strike. ${answer_format(model)}" }
            Ok(given) => judge(model, given)
        }
    }
}

judge : Model, { value : U64, tol : Str } -> Model
judge = |model, given| {
    if given.value == model.q_base and given.tol == model.q_tol {
        correct(model)
    } else if given.value == model.q_base {
        strike(model, "Value right, but the tolerance letter does not match the code")
    } else {
        strike(model, "Wrong")
    }
}

correct : Model -> Model
correct = |model| {
    round = model.cleared + 1
    bonus = if model.q_tol != "" { 50 } else { 0 }
    points = 100 + model.cleared * 50 + bonus
    bonus_note = if bonus > 0 { " (includes 50 tolerance bonus)" } else { "" }
    if round == 8 {
        score = model.score + points + 250
        {
            ..model,
            phase: "won",
            cleared: 8,
            score,
            hinted: Bool.False,
            ok: Bool.True,
            message: "Correct! +${points.to_str()} pts${bonus_note}. YOU WIN! Final score ${score.to_str()} (includes 250 win bonus). Type next for seed ${((model.seed + 1) % 100000).to_str()}.",
        }
    } else {
        advanced = {
            ..model,
            cleared: round,
            score: model.score + points,
            ok: Bool.True,
            message: "Correct! +${points.to_str()} pts${bonus_note}. Round ${(round + 1).to_str()}/8.",
        }
        ask(advanced, round + 1)
    }
}

strike : Model, Str -> Model
strike = |model, lead| {
    strikes = model.strikes + 1
    if strikes >= 3 {
        value = if model.q_ind { ind_unit(model.q_base) } else { cap_unit(model.q_base) }
        tol_note = if model.q_tol == "" { "" } else { " ${tolerance(model.q_tol)}" }
        {
            ..model,
            phase: "lost",
            strikes: 3,
            ok: Bool.False,
            message: "${lead} - strike 3/3. GAME OVER! It was ${value}${tol_note}. Final score ${model.score.to_str()}. Type next for seed ${((model.seed + 1) % 100000).to_str()}.",
        }
    } else {
        danger = if strikes == 2 { " DANGER: one strike left!" } else { "" }
        {
            ..model,
            strikes,
            ok: Bool.False,
            message: "${lead} - strike ${strikes.to_str()}/3. Same code again.${danger}",
        }
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    round = if model.phase == "won" { 8 } else { model.cleared + 1 }
    status = "Challenge seed ${model.seed.to_str()}: Round ${round.to_str()}/8  Score: ${model.score.to_str()}  Strikes: ${model.strikes.to_str()}/3  Goal: clear 8 rounds"
    next_seed = ((model.seed + 1) % 100000).to_str()
    if model.phase == "won" {
        [
            status,
            "YOU WIN! Cleared 8/8 rounds. Final score: ${model.score.to_str()}.",
            "Type next for a new run (seed ${next_seed}), or cap/ind to decode.",
        ]
    } else if model.phase == "lost" {
        value = if model.q_ind { ind_unit(model.q_base) } else { cap_unit(model.q_base) }
        tol_note = if model.q_tol == "" { "" } else { " ${tolerance(model.q_tol)}" }
        [
            status,
            "GAME OVER: 3 strikes in round ${round.to_str()}. The code ${model.q_code} was ${value}${tol_note}.",
            "Final score: ${model.score.to_str()}. Type next for a new run (seed ${next_seed}), or cap/ind to decode.",
        ]
    } else {
        kind = if model.q_ind { "Inductor" } else { "Capacitor" }
        expected = if model.q_ind {
            "Expected unit: uH for a plain number (answer <uH>), or attach/space a unit: answer <number>uH, answer <number> uH, answer <number>mH."
        } else {
            "Expected unit: pF for a plain number (answer <pF>), or attach/space a unit: answer <number>nF, answer <number> nF, answer <number>uF."
        }
        asked = [status, "Question: ${kind} code ${model.q_code}", expected]
        with_tol = if model.q_tol != "" {
            List.append(asked, "Tolerance matters: append the letter as its own word, e.g. answer <value> <letter>.")
        } else {
            asked
        }
        with_hint = if model.hinted { List.append(with_tol, hint_text(model)) } else { with_tol }
        if model.strikes == 2 {
            List.append(with_hint, "DANGER: one strike left!")
        } else {
            with_hint
        }
    }
}

lines : Model -> List(Str)
lines = |model| {
    if model.phase != "idle" {
        challenge_lines(model)
    } else if !model.has_value {
        []
    } else {
        value_line = if model.is_ind {
            "Inductance: ${ind_unit(model.base)} (${model.base.to_str()} uH)"
        } else {
            "Capacitance: ${cap_unit(model.base)} (${model.base.to_str()} pF)"
        }
        tol_line = if model.tol == "" { "Tolerance: not marked" } else { "Tolerance: ${model.tol}" }
        kind_line = if model.is_ind { "Kind: inductor" } else { "Kind: capacitor" }
        [kind_line, "Code: ${model.code}", value_line, tol_line]
    }
}

bool_digit : Bool -> Str
bool_digit = |flag| if flag { "1" } else { "0" }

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

## Idle snapshots keep the legacy plain-command form exactly. A challenge
## snapshot carries the whole run - seed, phase, progress, score, strikes,
## hint, question, ok, and the message as the trailing remainder - so it
## restores the exact model. (Starting a run clears the decoder, and
## decoding clears a finished run, so the two never coexist.)
snapshot_body : Model -> Str
snapshot_body = |model| {
    if model.phase != "idle" {
        "challenge ${model.seed.to_str()} ${model.phase} ${model.cleared.to_str()} ${model.score.to_str()} ${model.strikes.to_str()} ${bool_digit(model.hinted)} ${model.q_code} ${bool_digit(model.q_ind)} ${bool_digit(model.ok)} ${model.message}"
    } else if !model.has_value {
        ""
    } else if model.is_ind {
        "ind ${model.code}"
    } else {
        "cap ${model.code}"
    }
}

restore_challenge : Str -> Model
restore_challenge = |text| {
    words = Str.split_on(text, " ")
    seed = parse_nat(Commands.arg(words, 1))
    phase = Commands.arg(words, 2)
    cleared = parse_nat(Commands.arg(words, 3))
    score = parse_nat(Commands.arg(words, 4))
    strikes = parse_nat(Commands.arg(words, 5))
    hinted = parse_nat(Commands.arg(words, 6))
    q_code = Commands.arg(words, 7)
    q_ind = parse_nat(Commands.arg(words, 8))
    ok = parse_nat(Commands.arg(words, 9))
    message = Str.join_with(List.drop_first(words, 10), " ")
    consistent = (phase == "playing" and cleared < 8 and strikes < 3)
        or (phase == "won" and cleared == 8 and strikes < 3)
        or (phase == "lost" and cleared < 8 and strikes == 3)
    if List.len(words) < 11 or seed > 99999 or score > 1000000 or hinted > 1 or q_ind > 1 or ok > 1 or !consistent {
        init(0)
    } else {
        match parse_code(q_code) {
            Err(_) => init(0)
            Ok(parsed) => {
                q_tol = if List.len(Str.to_utf8(q_code)) == 4 {
                    Str.from_utf8_lossy(List.drop_first(Str.to_utf8(q_code), 3))
                } else {
                    ""
                }
                {
                    ..init(seed),
                    phase,
                    cleared,
                    score,
                    strikes,
                    hinted: hinted == 1,
                    q_ind: q_ind == 1,
                    q_code,
                    q_base: parsed.mantissa * pow10(parsed.mult),
                    q_tol,
                    ok: ok == 1,
                    message,
                }
            }
        }
    }
}

restore_body : Str -> Model
restore_body = |text| {
    if Str.starts_with(text, "challenge ") {
        restore_challenge(text)
    } else if Str.starts_with(text, "cap ") or Str.starts_with(text, "ind ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

## Oracles: the issue's worked examples - 104 is 10 x 10^4 pF = 100 nF
## with K = +/-10%, and inductor 221 is 22 x 10^1 = 220 uH - plus typed
## errors and the snapshot round-trip.
expect lines(example(init(0))) == [
    "Kind: capacitor",
    "Code: 104K",
    "Capacitance: 100 nF (100000 pF)",
    "Tolerance: +/-10%",
]
expect lines(update(init(0), 1, "ind 221")) == [
    "Kind: inductor",
    "Code: 221",
    "Inductance: 220 uH (220 uH)",
    "Tolerance: not marked",
]
expect lines(update(init(0), 1, "cap 105")) == [
    "Kind: capacitor",
    "Code: 105",
    "Capacitance: 1 uF (1000000 pF)",
    "Tolerance: not marked",
]
expect lines(update(init(0), 1, "ind 100")) == [
    "Kind: inductor",
    "Code: 100",
    "Inductance: 10 uH (10 uH)",
    "Tolerance: not marked",
]
expect lines(update(init(0), 1, "cap 472J")) == [
    "Kind: capacitor",
    "Code: 472J",
    "Capacitance: 4700 pF (4700 pF)",
    "Tolerance: +/-5%",
]
expect !update(init(0), 1, "cap 10").ok
expect !update(init(0), 1, "cap 1044").ok
expect !update(init(0), 1, "cap 10A").ok
expect !update(init(0), 1, "cap abc").ok
expect !update(init(0), 1, "ind 2211").ok
expect update(example(init(0)), 1, "cap 99").base == 100000
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "ind 221"))) == update(init(0), 1, "ind 221")
expect Str.contains(records(example(init(0))), "100 nF")
expect Str.contains(view(example(init(0))), "Capacitor and Inductor Code Decoder")
expect Str.contains(stdio_view(update(init(0), 1, "ind 221")), "Inductance: 220 uH")

## Challenge oracles. Seed 0 asks 101, 274, 684J, 184J, 470, 121M,
## 336M, 823F; seed 1 opens with 121.
expect {
    started = update(init(0), 1, "challenge")
    started.phase == "playing" and started.q_code == "101" and !started.q_ind
        and started.cleared == 0 and started.score == 0 and started.strikes == 0
        and Str.contains(view(started), "Round 1/8")
        and Str.contains(view(started), "Score: 0")
        and Str.contains(view(started), "Strikes: 0/3")
        and Str.contains(view(started), "Goal: clear 8 rounds")
        and Str.contains(view(started), "Expected unit: pF")
        and update(init(0), 1, "challenge 1").q_code == "121"
        and !update(init(0), 1, "challenge 100000").ok
}
expect {
    ## Correct plain-number answer scores 100 and advances to round 2.
    started = update(init(0), 1, "challenge")
    scored = update(started, 1, "answer 100")
    scored.score == 100 and scored.cleared == 1 and scored.q_code == "274"
        and Str.contains(scored.message, "Correct! +100 pts")
        and Str.contains(view(scored), "Round 2/8")
}
expect {
    ## Wrong value is a strike; the same code is asked again.
    started = update(init(0), 1, "challenge")
    struck = update(started, 1, "answer 999")
    struck.strikes == 1 and struck.score == 0 and struck.q_code == "101"
        and struck.phase == "playing" and !struck.ok
        and Str.contains(struck.message, "strike 1/3")
}
expect {
    ## Malformed answers and wrong-kind units cost no strike.
    started = update(init(0), 1, "challenge")
    garbled = update(started, 1, "answer banana")
    wrong_unit = update(started, 1, "answer 100uH")
    garbled.strikes == 0 and wrong_unit.strikes == 0
        and !garbled.ok and !wrong_unit.ok and garbled.q_code == "101"
}
expect {
    ## Hint costs 30 once per round and reveals the multiplier.
    started = update(init(0), 1, "challenge")
    scored = update(started, 1, "answer 100")
    hinted = update(scored, 1, "hint")
    again = update(hinted, 1, "hint")
    hinted.score == 70 and hinted.hinted and again.score == 70
        and Str.contains(hinted.message, "multiply the mantissa by 10^4 pF")
        and Str.contains(view(hinted), "Hint: the third digit 4")
}
expect {
    ## From round 3 the tolerance letter matters: right value without
    ## it strikes, with it scores the 50 tolerance bonus.
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 100")
    m3 = update(m2, 1, "answer 270nF")
    no_letter = update(m3, 1, "answer 680nF")
    with_letter = update(no_letter, 1, "answer 0.68uF J")
    m3.q_code == "684J" and no_letter.strikes == 1 and no_letter.score == 250
        and Str.contains(no_letter.message, "tolerance letter")
        and with_letter.score == 500 and with_letter.cleared == 3
        and Str.contains(with_letter.message, "50 tolerance bonus")
}
expect {
    ## WIN playthrough, mixing every accepted answer form: plain,
    ## glued unit, decimal glued, spaced unit, inductor units, mH.
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 100")
    m3 = update(m2, 1, "answer 270nF")
    m4 = update(m3, 1, "answer 0.68uF J")
    m5 = update(m4, 1, "answer 180 nF J")
    m6 = update(m5, 1, "answer 47uH")
    m7 = update(m6, 1, "answer 120 uH M")
    m8 = update(m7, 1, "answer 33uF M")
    won = update(m8, 1, "answer 82mH F")
    m6.q_code == "121M" and m6.q_ind and won.phase == "won" and won.cleared == 8
        and won.score == 2700 and Str.contains(won.message, "YOU WIN")
        and Str.contains(view(won), "YOU WIN! Cleared 8/8 rounds")
        and restore_body(snapshot_body(won)) == won
        and update(won, 1, "next").seed == 1
        and update(won, 1, "next").q_code == "121"
        and update(won, 1, "next").score == 0
        and update(won, 1, "next").phase == "playing"
}
expect {
    ## LOSE playthrough: DANGER at two strikes, game over at three,
    ## next starts seed + 1.
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    lost = update(m3, 1, "answer 1")
    m3.strikes == 2 and Str.contains(view(m3), "DANGER: one strike left!")
        and Str.contains(m3.message, "DANGER")
        and lost.phase == "lost" and lost.strikes == 3
        and Str.contains(lost.message, "GAME OVER! It was 100 pF")
        and Str.contains(view(lost), "GAME OVER: 3 strikes in round 1")
        and restore_body(snapshot_body(lost)) == lost
        and update(lost, 1, "next").seed == 1
        and update(lost, 1, "next").strikes == 0
        and !update(m1, 1, "next").ok
}
expect {
    ## Mid-run snapshot round-trips the exact model, hint and strike
    ## included; decoding is refused mid-run without disturbing it.
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 100")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "answer 1")
    blocked = update(m4, 1, "cap 274")
    restore_body(snapshot_body(m4)) == m4 and m4.score == 70 and m4.strikes == 1
        and !blocked.ok and blocked.q_code == "274" and blocked.score == 70
        and restore_body(snapshot_body(blocked)) == blocked
}
expect {
    ## Legacy snapshots restore exactly as before.
    restore_body("cap 104K") == update(init(0), 1, "cap 104K")
        and restore_body("ind 221") == update(init(0), 1, "ind 221")
        and snapshot_body(restore_body("cap 104K")) == "cap 104K"
        and snapshot_body(restore_body("ind 221")) == "ind 221"
        and snapshot_body(init(0)) == ""
}
expect Str.contains(view(init(0)), "[Challenge] [Hint] [Next] [Help] [Reset]")
    and Str.contains(stdio_view(init(0)), "[Challenge] [Hint] [Next] [Help] [Reset]")
