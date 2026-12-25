import kit.Commands
import kit.Panel
import shared.Portions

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
    program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init: init,
        update: |model, line| update(model, 1, line),
        view: stdio_view,
    }
}

YarnWeight := [Lace, Fingering, Sport, DK, Worsted, Aran, Bulky, SuperBulky, UnknownWeight].{}
ScaleResult : {
    required_milli_meters : U64,
    pattern_weight : YarnWeight,
    substitute_weight : YarnWeight,
    skein_milli_meters : U64,
    skein_milli_grams : U64,
    skeins : U64,
    purchased_milli_meters : U64,
    project_milli_grams : U64,
    gauge_risk : Bool,
}
ScaleCheck := [InvalidInput, Calculated(ScaleResult)].{}
Model : { result : ScaleResult, has_result : Bool, last_input : Str, message : Str, ok : Bool, gmode : U64, score : U64, lives : U64, streak : U64, round_no : U64, seed : U64, target : U64, prompt : Str, hinted : Bool }

app_id = "yarn-yardage-scaler"
title = "Yarn Yardage & Substitution Scaler"
help = "Try scale 1000 worsted dk 150 50 (required m, pattern weight, substitute weight, skein m, grams per skein). Or play the arcade challenge: challenge starts a seeded 9-round quiz (goal 600, 3 lives), answer <value> (or guess) answers, hint costs 25 points, next skips a round, restart retries the seed."

empty_result : ScaleResult
empty_result = {
    required_milli_meters: 0,
    pattern_weight: Worsted,
    substitute_weight: Worsted,
    skein_milli_meters: 0,
    skein_milli_grams: 0,
    skeins: 0,
    purchased_milli_meters: 0,
    project_milli_grams: 0,
    gauge_risk: Bool.False,
}

init : U64 -> Model
init = |_seed| {
    result: empty_result,
    has_result: Bool.False,
    last_input: "",
    message: help,
    ok: Bool.True, gmode: 0, score: 0, lives: 0, streak: 0, round_no: 0, seed: 0, target: 0, prompt: "", hinted: Bool.False,
}

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: view_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |words, index| Commands.arg(words, index)

parse_weight : Str -> YarnWeight
parse_weight = |text| match text {
    "lace" => Lace
    "fingering" => Fingering
    "sport" => Sport
    "dk" => DK
    "worsted" => Worsted
    "aran" => Aran
    "bulky" => Bulky
    "super-bulky" => SuperBulky
    _ => UnknownWeight
}

weight_name : YarnWeight -> Str
weight_name = |weight| match weight {
    Lace => "Lace"
    Fingering => "Fingering"
    Sport => "Sport"
    DK => "DK"
    Worsted => "Worsted"
    Aran => "Aran"
    Bulky => "Bulky"
    SuperBulky => "Super-bulky"
    UnknownWeight => "Unknown"
}

weight_token : YarnWeight -> Str
weight_token = |weight| match weight {
    Lace => "lace"
    Fingering => "fingering"
    Sport => "sport"
    DK => "dk"
    Worsted => "worsted"
    Aran => "aran"
    Bulky => "bulky"
    SuperBulky => "super-bulky"
    UnknownWeight => "unknown"
}

## All lengths and masses are integer thousandths of their displayed unit.
## Ceiling division buys enough whole skeins without using floating point.
calculate : U64, YarnWeight, YarnWeight, U64, U64 -> ScaleCheck
calculate = |required_mm, pattern_weight, substitute_weight, skein_mm, skein_mg| {
    if required_mm == 0 or required_mm == Portions.invalid
        or skein_mm == 0 or skein_mm == Portions.invalid
        or skein_mg == 0 or skein_mg == Portions.invalid
        or weight_token(pattern_weight) == "unknown" or weight_token(substitute_weight) == "unknown"
    {
        InvalidInput
    } else {
        base_skeins = required_mm / skein_mm
        extra_skein = if required_mm % skein_mm == 0 { 0 } else { 1 }
        skeins = base_skeins + extra_skein
        Calculated({
            required_milli_meters: required_mm,
            pattern_weight,
            substitute_weight,
            skein_milli_meters: skein_mm,
            skein_milli_grams: skein_mg,
            skeins,
            purchased_milli_meters: skeins * skein_mm,
            project_milli_grams: skeins * skein_mg,
            gauge_risk: weight_token(pattern_weight) != weight_token(substitute_weight),
        })
    }
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

example : Model -> Model
example = |model| {
    if model.has_result {
        { ..model, ok: Bool.True, message: "Your yarn calculation is unchanged. Use reset before trying the example." }
    } else {
        apply(model, ["scale", "1000", "worsted", "dk", "150", "50"])
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    if List.is_empty(words) {
        { ..model, ok: Bool.False, message: "Enter a scale command. Try help for an example." }
    } else if arg(words, 0) == "challenge" {
        challenge_cmd(model, words)
    } else if arg(words, 0) == "answer" or arg(words, 0) == "guess" {
        answer_cmd(model, words)
    } else if arg(words, 0) == "hint" and List.len(words) == 1 {
        hint_cmd(model)
    } else if arg(words, 0) == "next" and List.len(words) == 1 {
        next_cmd(model)
    } else if arg(words, 0) == "restart" and List.len(words) == 1 {
        restart_cmd(model)
    } else if arg(words, 0) == "challenge-state" {
        restore_challenge(model, words)
    } else if arg(words, 0) != "scale" or List.len(words) != 6 {
        { ..model, ok: Bool.False, message: help }
    } else {
        required_mm = Portions.amount(arg(words, 1), 3)
        pattern_weight = parse_weight(arg(words, 2))
        substitute_weight = parse_weight(arg(words, 3))
        skein_mm = Portions.amount(arg(words, 4), 3)
        skein_mg = Portions.amount(arg(words, 5), 3)
        match calculate(required_mm, pattern_weight, substitute_weight, skein_mm, skein_mg) {
            InvalidInput => {
                { ..model, ok: Bool.False, message: "Use positive yardage, skein length, and skein weight, plus a known yarn weight." }
            }
            Calculated(result) => {
                {
                    ..model,
                    result,
                    has_result: Bool.True,
                    last_input: Str.join_with(words, " "),
                    ok: Bool.True,
                    message: "Amounts use the same length unit. Swatch when the yarn weight changes.",
                }
            }
        }
    }
}

decimal : U64 -> Str
decimal = |amount| {
    whole = amount / 1000
    fraction = amount % 1000
    padded = fraction + 1000
    if fraction == 0 {
        whole.to_str()
    } else {
        digits = if fraction % 100 == 0 { padded / 100 } else if fraction % 10 == 0 { padded / 10 } else { padded }
        tail = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(digits.to_str()), 1))
        "${whole.to_str()}.${tail}"
    }
}

lines : Model -> List(Str)
lines = |model| {
    if !model.has_result {
        []
    } else {
        risk = if model.result.gauge_risk {
            "Gauge risk: ${weight_name(model.result.substitute_weight)} substituted for ${weight_name(model.result.pattern_weight)}; swatch before using."
        } else {
            "No yarn-weight mismatch."
        }
        [
            "Buy ${model.result.skeins.to_str()} skeins",
            "Purchased yardage: ${decimal(model.result.purchased_milli_meters)} m",
            "Total project weight: ${decimal(model.result.project_milli_grams)} g",
            risk,
        ]
    }
}

legacy_snapshot : Model -> Str
legacy_snapshot = |model| if model.has_result { model.last_input } else { "" }

legacy_restore : Str -> Model
legacy_restore = |text| {
    if Str.starts_with(text, "scale ") and List.len(Str.to_utf8(text)) <= 160 {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}


fail_msg : Model, Str -> Model
fail_msg = |model, text| { ..model, ok: Bool.False, message: text }

## Questions use the same ceiling-division calculate() as scale: level 1
## count skeins for round yardage, level 2 count skeins across a yarn
## weight substitution, level 3 give the total project weight in grams.
challenge_question : U64, U64 -> { prompt : Str, target : U64 }
challenge_question = |seed, round_no| {
    level = challenge_level(round_no)
    required = if level == 1 { (1 + challenge_pick(seed, round_no, 0, 9)) * 100 } else { 500 + challenge_pick(seed, round_no, 0, 16) * 100 }
    skein = if level == 1 { List.get([50, 100, 150, 200], challenge_pick(seed, round_no, 1, 4)) ?? 100 } else { 75 + challenge_pick(seed, round_no, 1, 8) * 25 }
    grams = List.get([25, 50, 100], challenge_pick(seed, round_no, 2, 3)) ?? 50
    weights = [Lace, Fingering, Sport, DK, Worsted, Aran, Bulky, SuperBulky]
    pattern = List.get(weights, challenge_pick(seed, round_no, 3, 8)) ?? Worsted
    substitute = List.get(weights, challenge_pick(seed, round_no, 4, 8)) ?? DK
    result = match calculate(required * 1000, pattern, substitute, skein * 1000, grams * 1000) {
        Calculated(r) => r
        InvalidInput => empty_result
    }
    if level == 3 {
        { prompt: "A project needs ${required.to_str()} m of ${weight_name(pattern)}; substitute ${weight_name(substitute)} skeins hold ${skein.to_str()} m and weigh ${grams.to_str()} g each — answer the total project weight in grams like answer 350.", target: result.project_milli_grams / 1000 }
    } else {
        { prompt: "A project needs ${required.to_str()} m of ${weight_name(pattern)}; substitute ${weight_name(substitute)} skeins hold ${skein.to_str()} m each — answer how many skeins to buy like answer 7.", target: result.skeins }
    }
}

## Plain count, optionally followed by a unit word (skeins, g, grams).
parse_answer : Str -> U64
parse_answer = |text| {
    words = Str.split_on(text, " ")
    first = List.get(words, 0) ?? ""
    value = parse_nat(first)
    unit_ok = List.len(words) == 1 or (List.len(words) == 2 and List.contains(["skeins", "skein", "g", "grams", "gram"], List.get(words, 1) ?? ""))
    if value == 999999999 or !unit_ok { 0 } else { value }
}

check_answer : Model, Str -> U64
check_answer = |model, text| {
    guess = parse_answer(text)
    if guess == 0 { 0 } else if guess == model.target { 1 } else { 2 }
}

answer_display : Model -> Str
answer_display = |model| model.target.to_str()

perfect_answer : Model -> Str
perfect_answer = |model| model.target.to_str()

hint_text : Model, Str -> Str
hint_text = |model, prefix| "${prefix} divide required yardage by skein yardage and round up to whole skeins; total weight is skeins times grams per skein. ${model.prompt}"
## Arcade-quarter challenge: 9 seeded rounds in 3 escalating levels,
## 3 lives, goal 600. Correct answers pay 50 + 50/level plus a streak
## bonus; hint costs 25 points once per round; next skips a round (or,
## after the end, starts the next seed); restart retries the seed.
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

## Challenge status under any normal result, plus the declared button row
## hosts render as default controls / auto text box / Quake terminal keys.
game_lines : Model -> List(Str)
game_lines = |model| {
    buttons = "[Challenge] [Hint] [Next] [Help]"
    if model.gmode == 0 {
        [buttons]
    } else {
        status = "Score: ${model.score.to_str()} / Goal: ${challenge_goal.to_str()}  Streak: ${model.streak.to_str()}  Level: ${challenge_level(model.round_no).to_str()}  Round: ${model.round_no.to_str()}/${challenge_rounds.to_str()}  Lives: ${model.lives.to_str()}"
        headline = if model.gmode == 1 {
            model.prompt
        } else if model.gmode == 2 {
            "🏆 You win! Final score ${model.score.to_str()}."
        } else {
            "Game over. Final score ${model.score.to_str()}."
        }
        base = [status, headline]
        warned = if model.gmode == 1 and model.lives == 1 { List.append(base, "⚠ Danger: 1 life left!") } else { base }
        List.append(warned, buttons)
    }
}

view_lines : Model -> List(Str)
view_lines = |model| List.concat(lines(model), game_lines(model))

start_challenge : Model, U64 -> Model
start_challenge = |model, seed| {
    question = challenge_question(seed, 1)
    { ..model, gmode: 1, score: 0, lives: 3, streak: 0, round_no: 1, seed, target: question.target, prompt: question.prompt, hinted: Bool.False, ok: Bool.True, message: "Challenge started (seed ${seed.to_str()})! ${question.prompt} Hint costs 25 points, next skips a round." }
}

challenge_cmd : Model, List(Str) -> Model
challenge_cmd = |model, words| {
    if List.len(words) == 1 {
        start_challenge(model, if model.seed == 0 { 1 } else { model.seed + 1 })
    } else if List.len(words) == 2 {
        seed = parse_nat(Commands.arg(words, 1))
        if seed == 0 or seed > 100000000 {
            fail_msg(model, "Enter challenge or challenge <seed>, like challenge 42.")
        } else {
            start_challenge(model, seed)
        }
    } else {
        fail_msg(model, "Enter challenge or challenge <seed>, like challenge 42.")
    }
}

finish_challenge : Model, Str -> Model
finish_challenge = |model, prefix| {
    won = model.score >= challenge_goal
    gmode = if won { 2 } else { 3 }
    verdict = if won { "You win! 🏆" } else { "Game over." }
    { ..model, gmode, target: 0, prompt: "", ok: Bool.True, message: "${prefix} ${verdict} Final score ${model.score.to_str()} / goal ${challenge_goal.to_str()}. Type restart to retry seed ${model.seed.to_str()}, or next for a new seed." }
}

advance_challenge : Model, Str -> Model
advance_challenge = |model, prefix| {
    if model.round_no >= challenge_rounds {
        finish_challenge(model, prefix)
    } else {
        round_no = model.round_no + 1
        question = challenge_question(model.seed, round_no)
        { ..model, round_no, target: question.target, prompt: question.prompt, hinted: Bool.False, ok: Bool.True, message: "${prefix} Round ${round_no.to_str()} of ${challenge_rounds.to_str()} (level ${challenge_level(round_no).to_str()}): ${question.prompt}" }
    }
}

answer_text_of : List(Str) -> Str
answer_text_of = |words| List.fold(words, { index: 0, text: "" }, |acc, word| {
    if acc.index == 0 {
        { index: 1, text: "" }
    } else if acc.text == "" {
        { index: acc.index + 1, text: word }
    } else {
        { index: acc.index + 1, text: "${acc.text} ${word}" }
    }
}).text

answer_cmd : Model, List(Str) -> Model
answer_cmd = |model, words| {
    if model.gmode != 1 {
        fail_msg(model, "No challenge is running. Type challenge to start one.")
    } else {
        verdict = check_answer(model, answer_text_of(words))
        if verdict == 0 {
            fail_msg(model, "Enter a count like answer 7, answer 7 skeins or answer 350g.")
        } else if verdict == 1 {
            bonus = if model.streak > 5 { 50 } else { model.streak * 10 }
            points = 50 + challenge_level(model.round_no) * 50 + bonus
            scored = { ..model, score: model.score + points, streak: model.streak + 1 }
            advance_challenge(scored, "Correct! +${points.to_str()} points (score ${scored.score.to_str()}).")
        } else {
            lives = model.lives - 1
            hurt = { ..model, lives, streak: 0 }
            if lives == 0 {
                { ..hurt, gmode: 3, target: 0, prompt: "", ok: Bool.False, message: "Wrong — out of lives! The answer was ${answer_display(model)}. Final score ${model.score.to_str()} / goal ${challenge_goal.to_str()}. Type restart to retry, or next for a new seed." }
            } else {
                life_word = if lives == 1 { "life" } else { "lives" }
                warning = if lives == 1 { " ⚠ Danger: 1 life left!" } else { "" }
                fail_msg(hurt, "Wrong — ${lives.to_str()} ${life_word} left.${warning} ${model.prompt}")
            }
        }
    }
}

hint_cmd : Model -> Model
hint_cmd = |model| {
    if model.gmode != 1 {
        fail_msg(model, "No challenge is running. Type challenge to start one.")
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
    if model.gmode == 1 {
        advance_challenge({ ..model, streak: 0 }, "Skipped — the answer was ${answer_display(model)}.")
    } else if model.gmode == 2 or model.gmode == 3 {
        start_challenge(model, model.seed + 1)
    } else {
        fail_msg(model, "No challenge is running. Type challenge to start one.")
    }
}

restart_cmd : Model -> Model
restart_cmd = |model| start_challenge(model, if model.seed == 0 { 1 } else { model.seed })

## Snapshot form for challenge state: numeric state, then the legacy
## snapshot text, replayed so the normal result matches. Prompt/target
## are re-derived from seed+round_no, never stored.
restore_challenge : Model, List(Str) -> Model
restore_challenge = |model, words| {
    seed = parse_nat(Commands.arg(words, 1))
    round_no = parse_nat(Commands.arg(words, 2))
    score = parse_nat(Commands.arg(words, 3))
    lives = parse_nat(Commands.arg(words, 4))
    streak = parse_nat(Commands.arg(words, 5))
    gmode = parse_nat(Commands.arg(words, 6))
    hinted = parse_nat(Commands.arg(words, 7))
    legacy = List.fold(words, { index: 0, text: "" }, |acc, word| {
        if acc.index < 8 {
            { index: acc.index + 1, text: "" }
        } else if acc.text == "" {
            { index: acc.index + 1, text: word }
        } else {
            { index: acc.index + 1, text: "${acc.text} ${word}" }
        }
    }).text
    valid = seed >= 1 and seed <= 100000000 and round_no >= 1 and round_no <= challenge_rounds and score <= 100000 and lives <= 3 and streak <= challenge_rounds and gmode >= 1 and gmode <= 3 and hinted <= 1 and (gmode != 1 or lives >= 1)
    if !valid {
        fail_msg(model, "That challenge snapshot is not valid.")
    } else {
        base = if legacy == "" { init(0) } else { legacy_restore(legacy) }
        if legacy != "" and legacy_snapshot(base) != legacy {
            fail_msg(model, "That challenge snapshot is not valid.")
        } else {
            question = challenge_question(seed, round_no)
            prompt = if gmode == 1 { question.prompt } else { "" }
            target = if gmode == 1 { question.target } else { 0 }
            message = if gmode == 1 {
                "Challenge restored. ${question.prompt}"
            } else if gmode == 2 {
                "Challenge restored: you won with ${score.to_str()} points! Type restart or next."
            } else {
                "Challenge restored: game over with ${score.to_str()} points. Type restart or next."
            }
            { ..base, gmode, score, lives, streak, round_no, seed, target, prompt, hinted: hinted == 1, ok: Bool.True, message }
        }
    }
}

## Test driver: answer every round exactly, through the public commands.
challenge_play_perfect : U64 -> Model
challenge_play_perfect = |seed| List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], update(init(0), 1, "challenge ${seed.to_str()}"), |model, _round| update(model, 1, "answer ${perfect_answer(model)}"))

## With no challenge running the snapshot is exactly the legacy form, so
## old snapshots restore unchanged; a challenge adds its numeric state
## ahead of the same legacy text (aliases like guess are never stored).
snapshot : Model -> Str
snapshot = |model| {
    if model.gmode == 0 {
        legacy_snapshot(model)
    } else {
        hinted = if model.hinted { "1" } else { "0" }
        state = "challenge-state ${model.seed.to_str()} ${model.round_no.to_str()} ${model.score.to_str()} ${model.lives.to_str()} ${model.streak.to_str()} ${model.gmode.to_str()} ${hinted}"
        legacy = legacy_snapshot(model)
        if legacy == "" { state } else { "${state} ${legacy}" }
    }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "challenge-state ") {
        restored = restore_challenge(init(0), Str.split_on(text, " "))
        if restored.ok { restored } else { init(0) }
    } else {
        legacy_restore(text)
    }
}


## Oracle: exact integer ceiling arithmetic, total mass, and gauge mismatch.
expect {
    match calculate(1000000, Worsted, DK, 150000, 50000) {
        Calculated(result) =>
            result.skeins == 7
                and result.purchased_milli_meters == 1050000
                and result.project_milli_grams == 350000
                and result.gauge_risk
        InvalidInput => Bool.False
    }
}

## Oracle: exact fit and smallest positive fixed-point quantities stay exact.
expect {
    match calculate(1, Lace, Lace, 1, 1) {
        Calculated(result) =>
            result.skeins == 1
                and result.purchased_milli_meters == 1
                and result.project_milli_grams == 1
                and !result.gauge_risk
        InvalidInput => Bool.False
    }
}

## Largest supported input remains within the exact integer range.
expect {
    max = Portions.amount("999999.999", 3)
    match calculate(max, Worsted, Worsted, 1, 1) {
        Calculated(result) => result.skeins == 999999999 and result.purchased_milli_meters == max
        InvalidInput => Bool.False
    }
}

## The app presentation matches the same hand-calculated worked example.
expect lines(example(init(0))) == [
    "Buy 7 skeins",
    "Purchased yardage: 1050 m",
    "Total project weight: 350 g",
    "Gauge risk: DK substituted for Worsted; swatch before using.",
]

## Zero or malformed measurements return an error and preserve the accepted state.
expect {
    good = update(init(0), 1, "scale 1000 worsted dk 150 50")
    bad = update(good, 1, "scale 1000 worsted dk 0 50")
    malformed = update(init(0), 1, "scale 1.0000 worsted dk 1 50")
    empty = update(init(0), 1, "")
    !bad.ok and snapshot(bad) == snapshot(good) and !malformed.ok and !empty.ok
}

## Snapshot and restore preserve the accepted calculation and its view.
expect {
    state = update(init(0), 1, "scale 1000 worsted dk 150 50")
    restored = restore(snapshot(state))
    snapshot(restored) == snapshot(state)
        and lines(restored) == lines(state)
        and Str.contains(view(restored), "Yarn Yardage & Substitution Scaler")
}

## Oracle: unknown yarn weights are rejected as invalid input.
expect {
    bad_pattern = match calculate(1000, UnknownWeight, Worsted, 150, 50) {
        InvalidInput => Bool.True
        Calculated(_) => Bool.False
    }
    bad_substitute = match calculate(1000, Worsted, UnknownWeight, 150, 50) {
        InvalidInput => Bool.True
        Calculated(_) => Bool.False
    }
    bad_pattern and bad_substitute
}

## Challenge: seeded determinism, hint/next, win/lose to completion,
## restart after the end, and snapshot restore (legacy and challenge).
expect update(init(0), 1, "challenge 1").gmode == 1 and update(init(0), 1, "challenge 1").lives == 3
expect Str.contains(view(update(init(0), 1, "challenge 1")), "[Challenge] [Hint] [Next] [Help]")
expect Str.contains(view(update(init(0), 1, "challenge 1")), "Score: 0 / Goal: 600  Streak: 0  Level: 1  Round: 1/9  Lives: 3")
expect update(update(init(0), 1, "challenge 1"), 1, Str.concat("guess ", update(init(0), 1, "challenge 1").target.to_str())).round_no == 2
expect update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target.to_str())).score == 100
expect update(update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target.to_str())), 1, "hint").score == 75
expect update(update(update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target.to_str())), 1, "hint"), 1, "hint").score == 75
expect update(update(init(0), 1, "challenge 1"), 1, "hint").score == 0
expect update(update(update(init(0), 1, "challenge 1"), 1, "next"), 1, "next").round_no == 3
expect List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], update(init(0), 1, "challenge 1"), |model, _round| update(model, 1, "next")).gmode == 3
expect challenge_play_perfect(1).gmode == 2 and challenge_play_perfect(1).score == 1650 and challenge_play_perfect(1).streak == 9
expect update(challenge_play_perfect(1), 1, "next").seed == 2 and update(challenge_play_perfect(1), 1, "next").gmode == 1
expect update(challenge_play_perfect(1), 1, "restart").seed == 1 and update(challenge_play_perfect(1), 1, "restart").round_no == 1
expect update(update(init(0), 1, "challenge 1"), 1, "answer 9999").lives == 2
expect Str.contains(view(update(update(update(init(0), 1, "challenge 1"), 1, "answer 9999"), 1, "answer 9999")), "Danger: 1 life left")
expect update(update(update(update(init(0), 1, "challenge 1"), 1, "answer 9999"), 1, "answer 9999"), 1, "answer 9999").gmode == 3
expect update(update(update(update(update(init(0), 1, "challenge 1"), 1, "answer 9999"), 1, "answer 9999"), 1, "answer 9999"), 1, "restart").lives == 3
expect challenge_play_perfect(1).seed == 1 and challenge_play_perfect(1).round_no == 9 and challenge_play_perfect(1).lives == 3 and challenge_play_perfect(1).hinted == Bool.False
expect legacy_snapshot(challenge_play_perfect(1)) == ""
expect snapshot(challenge_play_perfect(1)) == "challenge-state 1 9 1650 3 9 2 0"
expect restore("challenge-state 1 9 1650 3 9 2 0").gmode == 2 and restore("challenge-state 1 9 1650 3 9 2 0").score == 1650
expect restore(snapshot(challenge_play_perfect(1))).gmode == 2 and restore(snapshot(challenge_play_perfect(1))).score == 1650
expect restore(snapshot(update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target.to_str())))).score == 100
expect !update(init(0), 1, "answer 9999").ok and !update(init(0), 1, "hint").ok and !update(init(0), 1, "next").ok
expect parse_answer("7") == 7 and parse_answer("7 skeins") == 7 and parse_answer("350 grams") == 350 and parse_answer("banana") == 0
expect snapshot(example(init(0))) == "scale 1000 worsted dk 150 50" and restore("scale 1000 worsted dk 150 50").has_result and restore("scale 1000 worsted dk 150 50").result.skeins == 7
expect restore(snapshot(update(update(update(init(0), 1, "challenge 1"), 1, "scale 1000 worsted dk 150 50"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target.to_str())))).has_result
