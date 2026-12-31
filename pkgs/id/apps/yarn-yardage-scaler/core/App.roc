import kit.Commands
import kit.Panel
import shared.Portions
import primitives.OptionalCap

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
Model : { result : ScaleResult, has_result : Bool, last_input : Str, message : Str, ok : Bool, gmode : U64, score : U64, lives : U64, streak : U64, round_no : U64, seed : U64, target : U64, prompt : Str, hinted : Bool, correct : U64, seed_hi : U64, step : U64 }

app_id = "yarn-yardage-scaler"
title = "Yarn Yardage & Substitution Scaler"
help = "Try scale 1000 worsted dk 150 50 (required m, pattern weight, substitute weight, skein m, grams per skein). Or play the arcade challenge: challenge (or challenge <seed>) starts a seeded 9-round quiz. GOAL: 600+ points and 6+ correct answers with 3 lives; grades run F, D, C, B, A, S. Answer with the Buttons row or answer <value> (guess is an alias). The calculator is locked and cleared during a run. hint costs 25 points once per round and needs 25 points in hand; next skips a round for no points without revealing its answer; restart and next after the end start a fresh seed — a played seed is burned and never replays, so revealed answers and paid hints cannot be farmed or refunded."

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

## Seed 0 is the legacy start (first challenge seed 1). Any other host
## seed maps into 1..100000000 and becomes the first challenge seed:
## seed_hi is the highest seed already burned, so the next fresh seed
## is always seed_hi + 1 and a played seed can never be replayed.
init : U64 -> Model
init = |seed| {
    result: empty_result,
    has_result: Bool.False,
    last_input: "",
    message: help,
    ok: Bool.True, gmode: 0, score: 0, lives: 0, streak: 0, round_no: 0, seed: 0, target: 0, prompt: "", hinted: Bool.False, correct: 0, seed_hi: if seed == 0 { 0 } else { (seed - 1) % 100000000 }, step: 0,
}

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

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
    TooLong => { ..model, ok: Bool.False, message: "ERROR: Use at most 160 UTF-8 bytes." }
    Multiline => { ..model, ok: Bool.False, message: "ERROR: ${Commands.multiline_message}" }
    Help => { ..model, ok: Bool.True, message: help }
    Reset => reset_cmd(model)
    Example => example(model)
    Submit(words) => apply(model, words)
}

## Reset clears the calculator and abandons any run, but preserves the
## burned-seed watermark: resetting can never resurrect a played seed
## or refund a hint. With nothing played it is the legacy reset.
reset_cmd : Model -> Model
reset_cmd = |model| {
    if model.gmode == 0 {
        { ..init(0), seed_hi: model.seed_hi }
    } else {
        { ..init(0), seed_hi: model.seed_hi, message: "NOTICE: Run abandoned; seed ${model.seed.to_str()} is burned and will not replay. ${help}" }
    }
}

example : Model -> Model
example = |model| {
    if model.gmode == 1 {
        error_msg(model, "The calculator is locked during a challenge round. Answer, hint, or next.")
    } else if model.has_result {
        { ..model, ok: Bool.True, message: "NOTICE: Your yarn calculation is unchanged. Use reset before trying the example." }
    } else {
        apply(model, ["scale", "1000", "worsted", "dk", "150", "50"])
    }
}

## Junk is an ERROR with zero state change (snapshot unchanged).
## Snapshot forms (challenge-state, seed-state) are restore-only and
## are deliberately not routed here, so typing one cannot forge a run.
apply : Model, List(Str) -> Model
apply = |model, words| {
    if List.is_empty(words) {
        error_msg(model, "Enter a scale command, or challenge to play. Try help.")
    } else if arg(words, 0) == "challenge" {
        challenge_cmd(model, words)
    } else if arg(words, 0) == "answer" or arg(words, 0) == "guess" {
        answer_cmd(model, words)
    } else if arg(words, 0) == "hint" {
        if List.len(words) == 1 { hint_cmd(model) } else { error_msg(model, "Enter hint on its own.") }
    } else if arg(words, 0) == "next" {
        if List.len(words) == 1 { next_cmd(model) } else { error_msg(model, "Enter next on its own.") }
    } else if arg(words, 0) == "restart" {
        if List.len(words) == 1 { restart_cmd(model) } else { error_msg(model, "Enter restart on its own.") }
    } else if arg(words, 0) == "scale" and model.gmode == 1 {
        error_msg(model, "The calculator is locked during a challenge round. Answer, hint, or next.")
    } else if arg(words, 0) != "scale" or List.len(words) != 6 {
        error_msg(model, "Unknown command. Try help, challenge, or scale <required m> <pattern weight> <substitute weight> <skein m> <grams per skein>.")
    } else {
        required_mm = Portions.amount(arg(words, 1), 3)
        pattern_weight = parse_weight(arg(words, 2))
        substitute_weight = parse_weight(arg(words, 3))
        skein_mm = Portions.amount(arg(words, 4), 3)
        skein_mg = Portions.amount(arg(words, 5), 3)
        match calculate(required_mm, pattern_weight, substitute_weight, skein_mm, skein_mg) {
            InvalidInput => {
                error_msg(model, "Use positive yardage, skein length, and skein weight, plus a known yarn weight.")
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

## Calculator output is masked while a round is live, even if a
## restored legacy snapshot carried a calculation into the run.
lines : Model -> List(Str)
lines = |model| {
    if !model.has_result or model.gmode == 1 {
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

error_msg : Model, Str -> Model
error_msg = |model, text| { ..model, ok: Bool.False, message: "ERROR: ${text}" }

## Questions use the same ceiling-division calculate() as scale: level 1
## count skeins for round yardage, level 2 count skeins across a yarn
## weight substitution, level 3 give the total project weight in grams.
challenge_question : U64, U64 -> { prompt : Str, target : U64, step : U64 }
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
        { prompt: "A project needs ${required.to_str()} m of ${weight_name(pattern)}; substitute ${weight_name(substitute)} skeins hold ${skein.to_str()} m and weigh ${grams.to_str()} g each — answer the total project weight in grams like answer 350.", target: result.project_milli_grams / 1000, step: grams }
    } else {
        { prompt: "A project needs ${required.to_str()} m of ${weight_name(pattern)}; substitute ${weight_name(substitute)} skeins hold ${skein.to_str()} m each — answer how many skeins to buy like answer 7.", target: result.skeins, step: 1 }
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
hint_text = |model, prefix| {
    if challenge_level(model.round_no) == 3 {
        "${prefix} first count skeins (divide required yardage by skein yardage and round up), then multiply that count by the grams per skein. ${model.prompt}"
    } else {
        "${prefix} divide required yardage by skein yardage and round up to whole skeins — rounding down is the trap. ${model.prompt}"
    }
}
## Arcade-quarter challenge: 9 seeded rounds in 3 escalating levels
## (count skeins, count skeins at larger yardage across a substitution,
## then two-step total weight), 3 lives. GOAL is 600+ points AND 6+
## correct, so skipping ahead to the high-value rounds cannot win on
## a handful of answers. Correct answers pay 50 + 50/level plus a
## streak bonus; hint costs 25 points once per round and is refused
## below 25 points (never free); next skips without revealing the
## answer; restart/next after the end start a fresh, unplayed seed.
challenge_rounds : U64
challenge_rounds = 9

challenge_goal : U64
challenge_goal = 600

challenge_correct_needed : U64
challenge_correct_needed = 6

challenge_points : U64, U64 -> U64
challenge_points = |level, streak| 50 + level * 50 + (if streak > 5 { 50 } else { streak * 10 })

## Every grade is reachable in play: F skip out, D three early
## correct, C a win with mistakes, B six correct, A eight, S perfect.
challenge_grade : U64 -> Str
challenge_grade = |score| if score >= 1500 { "S" } else if score >= 1200 { "A" } else if score >= 900 { "B" } else if score >= challenge_goal { "C" } else if score >= 300 { "D" } else { "F" }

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

## Four plausible answer buttons: the target plus step-sized misses
## (one skein, or one skein's grams, out), rotated by seed+round so
## the correct button's position varies and nothing labels it. Every
## bracketed label is a verbatim command the parser accepts, so a run
## can be won (pick correct) or lost (pick wrong / next) by buttons.
answer_buttons : Model -> Str
answer_buttons = |model| {
    step = if model.step == 0 { 1 } else { model.step }
    choices = [model.target, model.target + step, model.target + step * 2, if model.target > step { model.target - step } else { model.target + step * 3 }]
    rotation = challenge_pick(model.seed, model.round_no, 9, 4)
    labels = List.map([0, 1, 2, 3], |index| "[answer ${(List.get(choices, (index + rotation) % 4) ?? model.target).to_str()}]")
    joined = Str.join_with(labels, " ")
    "Buttons: ${joined}"
}

## Challenge status under any normal result, plus state-aware verbatim
## Buttons rows hosts render as default controls / auto text box /
## Quake terminal keys. No dead buttons: hint only appears when it can
## be paid for or re-shown, example only when it would do something.
game_lines : Model -> List(Str)
game_lines = |model| {
    if model.gmode == 0 {
        buttons = if model.has_result { "Buttons: [challenge] [reset] [help]" } else { "Buttons: [challenge] [example] [help]" }
        ["GOAL: in the challenge, score ${challenge_goal.to_str()}+ with ${challenge_correct_needed.to_str()}+ correct in ${challenge_rounds.to_str()} rounds (3 lives).", buttons]
    } else {
        status = "Score: ${model.score.to_str()} / Goal: ${challenge_goal.to_str()}  Correct: ${model.correct.to_str()}/${challenge_correct_needed.to_str()}  Streak: ${model.streak.to_str()}  Level: ${challenge_level(model.round_no).to_str()}  Round: ${model.round_no.to_str()}/${challenge_rounds.to_str()}  Lives: ${model.lives.to_str()}"
        if model.gmode == 1 {
            remaining = challenge_rounds + 1 - model.round_no
            danger = if model.lives == 1 {
                "⚠ DANGER: 1 life left — one more wrong answer ends the run."
            } else if model.correct + remaining <= challenge_correct_needed {
                "⚠ DANGER: every remaining round must be answered correctly to reach ${challenge_correct_needed.to_str()} correct."
            } else if model.round_no >= 7 and model.score < challenge_goal {
                "⚠ DANGER: only ${remaining.to_str()} rounds left to reach ${challenge_goal.to_str()} points."
            } else {
                "DANGER: wrong answers cost a life and the calculator is locked."
            }
            goal = "GOAL: ${challenge_goal.to_str()}+ points and ${challenge_correct_needed.to_str()}+ correct by round ${challenge_rounds.to_str()}. ${danger}"
            actions = if model.hinted or model.score >= 25 { "Buttons: [hint] [next] [help]" } else { "Buttons: [next] [help]" }
            [status, goal, model.prompt, answer_buttons(model), actions]
        } else {
            headline = if model.gmode == 2 {
                "🏆 You win! Grade ${challenge_grade(model.score)} — final score ${model.score.to_str()}, ${model.correct.to_str()} correct."
            } else {
                "Game over. Grade ${challenge_grade(model.score)} — final score ${model.score.to_str()}, ${model.correct.to_str()} correct."
            }
            goal = if model.gmode == 2 {
                "GOAL reached: ${challenge_goal.to_str()}+ points and ${challenge_correct_needed.to_str()}+ correct. Seed ${model.seed.to_str()} is burned; restart starts a fresh seed."
            } else {
                "GOAL missed: needed ${challenge_goal.to_str()}+ points and ${challenge_correct_needed.to_str()}+ correct. Seed ${model.seed.to_str()} is burned; restart starts a fresh seed."
            }
            [status, headline, goal, "Buttons: [restart] [reset] [help]"]
        }
    }
}

view_lines : Model -> List(Str)
view_lines = |model| List.concat(lines(model), game_lines(model))

## Starting a run clears and locks the calculator oracle and burns
## the seed immediately (seed_hi), so no later restart, reset, or
## explicit challenge can replay it or refund anything spent on it.
start_challenge : Model, U64 -> Model
start_challenge = |model, seed| {
    question = challenge_question(seed, 1)
    { ..model, result: empty_result, has_result: Bool.False, last_input: "", gmode: 1, score: 0, lives: 3, streak: 0, round_no: 1, seed, seed_hi: seed, target: question.target, step: question.step, prompt: question.prompt, hinted: Bool.False, correct: 0, ok: Bool.True, message: "Challenge started (seed ${seed.to_str()})! GOAL: ${challenge_goal.to_str()}+ points and ${challenge_correct_needed.to_str()}+ correct in ${challenge_rounds.to_str()} rounds. Calculator locked. ${question.prompt} Hint costs 25 points once per round, next skips without revealing the answer." }
}

start_fresh_challenge : Model -> Model
start_fresh_challenge = |model| {
    if model.seed_hi >= 100000000 {
        error_msg(model, "No unplayed seeds remain in range.")
    } else {
        start_challenge(model, model.seed_hi + 1)
    }
}

challenge_cmd : Model, List(Str) -> Model
challenge_cmd = |model, words| {
    if model.gmode == 1 {
        error_msg(model, "A challenge is already running. Answer, hint, next, or reset to abandon it (its seed stays burned).")
    } else if List.len(words) == 1 {
        start_fresh_challenge(model)
    } else if List.len(words) == 2 {
        seed = parse_nat(Commands.arg(words, 1))
        if seed == 0 or seed > 100000000 {
            error_msg(model, "Enter challenge or challenge <seed>, like challenge 42.")
        } else if seed <= model.seed_hi {
            error_msg(model, "Seed ${seed.to_str()} has already been played and is burned. Enter challenge for a fresh seed, or a seed above ${model.seed_hi.to_str()}.")
        } else {
            start_challenge(model, seed)
        }
    } else {
        error_msg(model, "Enter challenge or challenge <seed>, like challenge 42.")
    }
}

finish_challenge : Model, Str -> Model
finish_challenge = |model, prefix| {
    won = model.score >= challenge_goal and model.correct >= challenge_correct_needed
    gmode = if won { 2 } else { 3 }
    verdict = if won { "You win! 🏆" } else { "Game over." }
    { ..model, gmode, target: 0, step: 0, prompt: "", hinted: Bool.False, ok: Bool.True, message: "${prefix} ${verdict} Grade ${challenge_grade(model.score)} — final score ${model.score.to_str()} / goal ${challenge_goal.to_str()}, ${model.correct.to_str()} correct / ${challenge_correct_needed.to_str()} needed. Restart or next starts a fresh seed; seed ${model.seed.to_str()} is burned." }
}

advance_challenge : Model, Str -> Model
advance_challenge = |model, prefix| {
    if model.round_no >= challenge_rounds {
        finish_challenge(model, prefix)
    } else {
        round_no = model.round_no + 1
        question = challenge_question(model.seed, round_no)
        { ..model, round_no, target: question.target, step: question.step, prompt: question.prompt, hinted: Bool.False, ok: Bool.True, message: "${prefix} Round ${round_no.to_str()} of ${challenge_rounds.to_str()} (level ${challenge_level(round_no).to_str()}): ${question.prompt}" }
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
        error_msg(model, "No challenge is running. Type challenge to start one.")
    } else {
        verdict = check_answer(model, answer_text_of(words))
        if verdict == 0 {
            error_msg(model, "Enter a count like answer 7, answer 7 skeins or answer 350 grams.")
        } else if verdict == 1 {
            points = challenge_points(challenge_level(model.round_no), model.streak)
            scored = { ..model, score: model.score + points, streak: model.streak + 1, correct: model.correct + 1 }
            advance_challenge(scored, "Correct! +${points.to_str()} points (score ${scored.score.to_str()}, ${scored.correct.to_str()} correct).")
        } else {
            lives = model.lives - 1
            hurt = { ..model, lives, streak: 0 }
            if lives == 0 {
                { ..hurt, gmode: 3, target: 0, step: 0, prompt: "", hinted: Bool.False, ok: Bool.False, message: "Wrong — out of lives! The answer was ${answer_display(model)} (seed ${model.seed.to_str()} is burned, so it cannot be replayed). Grade ${challenge_grade(model.score)} — final score ${model.score.to_str()} / goal ${challenge_goal.to_str()}, ${model.correct.to_str()} correct. Restart or next starts a fresh seed." }
            } else {
                life_word = if lives == 1 { "life" } else { "lives" }
                warning = if lives == 1 { " ⚠ DANGER: 1 life left!" } else { "" }
                fail_msg(hurt, "Wrong — ${lives.to_str()} ${life_word} left.${warning} ${model.prompt}")
            }
        }
    }
}

## Hints are capped at one paid hint per round and are never free:
## below 25 points the hint is refused with zero state change, so
## there is no score-0 hint to farm and no refund path via restart.
hint_cmd : Model -> Model
hint_cmd = |model| {
    if model.gmode != 1 {
        error_msg(model, "No challenge is running. Type challenge to start one.")
    } else if model.hinted {
        { ..model, ok: Bool.True, message: hint_text(model, "NOTICE: Hint already paid for this round:") }
    } else if model.score < 25 {
        error_msg(model, "A hint costs 25 points and your score is ${model.score.to_str()}. Answer a round correctly first.")
    } else {
        score = model.score - 25
        charged = { ..model, score, hinted: Bool.True }
        { ..charged, ok: Bool.True, message: hint_text(charged, "Hint (-25 points, score ${score.to_str()}):") }
    }
}

next_cmd : Model -> Model
next_cmd = |model| {
    if model.gmode == 1 {
        advance_challenge({ ..model, streak: 0 }, "Skipped round ${model.round_no.to_str()} — no points, streak reset, and the answer stays hidden.")
    } else if model.gmode == 2 or model.gmode == 3 {
        start_fresh_challenge(model)
    } else {
        error_msg(model, "No challenge is running. Type challenge to start one.")
    }
}

## Restart never retries a played seed: mid-run it is refused (it
## would replay seen prompts and refund hints), and after the end it
## starts the next fresh seed.
restart_cmd : Model -> Model
restart_cmd = |model| {
    if model.gmode == 1 {
        error_msg(model, "Cannot restart mid-run: seed ${model.seed.to_str()} is already burned. Finish it, next to skip a round, or reset to abandon it.")
    } else {
        start_fresh_challenge(model)
    }
}

## Rounds actually completed in a restored state: a finished run
## (win, or lose with lives left) completed all 9; a live run or a
## death completed round_no - 1.
completed_rounds : U64, U64, U64 -> U64
completed_rounds = |gmode, round_no, lives| if gmode == 2 or (gmode == 3 and lives > 0) { challenge_rounds } else { round_no - 1 }

## Highest score reachable after that many completed rounds (perfect
## streak, no hints paid). Bounds snapshot forgery to plausible runs.
max_score : U64 -> U64
max_score = |completed| List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], 0, |acc, round_no| if round_no <= completed { acc + challenge_points(challenge_level(round_no), round_no - 1) } else { acc })

## Lowest points the current streak alone must have paid, before any
## hint deductions (at most one 25-point hint per round touched).
min_streak_score : U64, U64 -> U64
min_streak_score = |completed, streak| if streak > completed { 0 } else { List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], 0, |acc, round_no| if round_no > completed - streak and round_no <= completed { acc + challenge_points(challenge_level(round_no), round_no - (completed - streak) - 1) } else { acc }) }

legacy_text_from : List(Str), U64 -> Str
legacy_text_from = |words, start| List.fold(words, { index: 0, text: "" }, |acc, word| {
    if acc.index < start {
        { index: acc.index + 1, text: "" }
    } else if acc.text == "" {
        { index: acc.index + 1, text: word }
    } else {
        { index: acc.index + 1, text: "${acc.text} ${word}" }
    }
}).text

## Snapshot form for challenge state: numeric state, then the legacy
## snapshot text, replayed so the normal result matches. Prompt,
## target, and step are re-derived from seed+round_no, never stored.
## The current form appends seed_hi and correct after the legacy
## fields; a legacy snapshot (nothing, or scale text, where seed_hi
## would sit) still restores, with seed_hi = its seed (burned) and
## correct = rounds completed, so its winnability is preserved.
## Forgery is bounded to states reachable in play: score within the
## perfect-streak maximum and the streak minimum, correct/streak
## within completed rounds, a win only at round 9 with the goal met,
## a lives-left loss only at round 9 with the goal missed.
restore_challenge : Model, List(Str) -> Model
restore_challenge = |model, words| {
    seed = parse_nat(Commands.arg(words, 1))
    round_no = parse_nat(Commands.arg(words, 2))
    score = parse_nat(Commands.arg(words, 3))
    lives = parse_nat(Commands.arg(words, 4))
    streak = parse_nat(Commands.arg(words, 5))
    gmode = parse_nat(Commands.arg(words, 6))
    hinted = parse_nat(Commands.arg(words, 7))
    is_new = List.len(words) >= 9 and Commands.arg(words, 8) != "scale"
    completed = if round_no >= 1 and round_no <= challenge_rounds { completed_rounds(gmode, round_no, lives) } else { 0 }
    seed_hi = if is_new { parse_nat(Commands.arg(words, 8)) } else { seed }
    correct = if is_new { parse_nat(Commands.arg(words, 9)) } else { completed }
    legacy = legacy_text_from(words, if is_new { 10 } else { 8 })
    valid = seed >= 1 and seed <= 100000000 and seed_hi >= seed and seed_hi <= 100000000
        and round_no >= 1 and round_no <= challenge_rounds and lives <= 3
        and streak <= completed and correct <= completed and streak <= correct
        and (streak < completed or correct == completed)
        and score <= max_score(completed)
        and score + 25 * (completed + 1) >= min_streak_score(completed, streak)
        and gmode >= 1 and gmode <= 3 and hinted <= 1
        and (gmode != 1 or lives >= 1)
        and (gmode != 2 or (round_no == challenge_rounds and lives >= 1 and score >= challenge_goal and correct >= challenge_correct_needed))
        and (gmode != 3 or lives == 0 or (round_no == challenge_rounds and (score < challenge_goal or correct < challenge_correct_needed)))
    if !valid {
        error_msg(model, "That challenge snapshot is not valid.")
    } else {
        base = if legacy == "" { init(0) } else { legacy_restore(legacy) }
        if legacy != "" and legacy_snapshot(base) != legacy {
            error_msg(model, "That challenge snapshot is not valid.")
        } else {
            question = challenge_question(seed, round_no)
            prompt = if gmode == 1 { question.prompt } else { "" }
            target = if gmode == 1 { question.target } else { 0 }
            step = if gmode == 1 { question.step } else { 0 }
            message = if gmode == 1 {
                "Challenge restored. ${question.prompt}"
            } else if gmode == 2 {
                "Challenge restored: you won, grade ${challenge_grade(score)}, with ${score.to_str()} points! Restart or next starts a fresh seed."
            } else {
                "Challenge restored: game over, grade ${challenge_grade(score)}, with ${score.to_str()} points. Restart or next starts a fresh seed."
            }
            { ..base, gmode, score, lives, streak, round_no, seed, seed_hi, correct, target, step, prompt, hinted: hinted == 1, ok: Bool.True, message }
        }
    }
}

## No run in progress but seeds already burned (or a host seed ahead):
## seed-state carries the watermark ahead of the legacy text so a
## restore cannot resurrect a played seed. Seed-state 0 is not a
## canonical snapshot (that state snapshots as plain legacy text).
restore_seed_state : Model, List(Str) -> Model
restore_seed_state = |model, words| {
    seed_hi = parse_nat(Commands.arg(words, 1))
    legacy = legacy_text_from(words, 2)
    if seed_hi < 1 or seed_hi > 100000000 {
        error_msg(model, "That seed snapshot is not valid.")
    } else {
        base = if legacy == "" { init(0) } else { legacy_restore(legacy) }
        if legacy != "" and legacy_snapshot(base) != legacy {
            error_msg(model, "That seed snapshot is not valid.")
        } else {
            { ..base, seed_hi, ok: Bool.True, message: "NOTICE: Restored. Seeds up to ${seed_hi.to_str()} are burned; challenge starts a fresh seed. ${help}" }
        }
    }
}

## Test drivers: play through the public commands only. Actions are
## 1 = answer correctly (the button label for the target), 2 = next,
## 3 = answer wrong, 4 = hint.
challenge_play_actions : U64, List(U64) -> Model
challenge_play_actions = |seed, actions| List.fold(actions, update(init(0), 1, "challenge ${seed.to_str()}"), |model, action| if action == 1 { update(model, 1, "answer ${perfect_answer(model)}") } else if action == 2 { update(model, 1, "next") } else if action == 3 { update(model, 1, "answer 9999") } else { update(model, 1, "hint") })

challenge_play_perfect : U64 -> Model
challenge_play_perfect = |seed| challenge_play_actions(seed, [1, 1, 1, 1, 1, 1, 1, 1, 1])

## With no challenge and no burned seed the snapshot is exactly the
## legacy form, so old snapshots restore unchanged; burned seeds add
## a seed-state watermark, and a challenge adds its numeric state
## ahead of the same legacy text (aliases like guess are never stored).
snapshot : Model -> Str
snapshot = |model| {
    if model.gmode == 0 and model.seed_hi == 0 {
        legacy_snapshot(model)
    } else if model.gmode == 0 {
        legacy = legacy_snapshot(model)
        if legacy == "" { "seed-state ${model.seed_hi.to_str()}" } else { "seed-state ${model.seed_hi.to_str()} ${legacy}" }
    } else {
        hinted = if model.hinted { "1" } else { "0" }
        state = "challenge-state ${model.seed.to_str()} ${model.round_no.to_str()} ${model.score.to_str()} ${model.lives.to_str()} ${model.streak.to_str()} ${model.gmode.to_str()} ${hinted} ${model.seed_hi.to_str()} ${model.correct.to_str()}"
        legacy = legacy_snapshot(model)
        if legacy == "" { state } else { "${state} ${legacy}" }
    }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "challenge-state ") {
        restored = restore_challenge(init(0), Str.split_on(text, " "))
        if restored.ok { restored } else { init(0) }
    } else if Str.starts_with(text, "seed-state ") {
        restored = restore_seed_state(init(0), Str.split_on(text, " "))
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

## Challenge: seeded start, verbatim state-aware Buttons rows whose
## labels are exact parser commands, GOAL/DANGER, and the answer
## choices include the target without labelling it.
expect update(init(0), 1, "challenge 1").gmode == 1 and update(init(0), 1, "challenge 1").lives == 3 and update(init(0), 1, "challenge").seed == 1
expect Str.contains(view(init(0)), "Buttons: [challenge] [example] [help]") and Str.contains(view(example(init(0))), "Buttons: [challenge] [reset] [help]")
expect Str.contains(view(update(init(0), 1, "challenge 1")), "Score: 0 / Goal: 600  Correct: 0/6  Streak: 0  Level: 1  Round: 1/9  Lives: 3")
expect Str.contains(view(update(init(0), 1, "challenge 1")), "GOAL: 600+ points and 6+ correct by round 9. DANGER:")
expect Str.contains(view(update(init(0), 1, "challenge 1")), "Buttons: [answer ") and Str.contains(view(update(init(0), 1, "challenge 1")), Str.concat(Str.concat("[answer ", update(init(0), 1, "challenge 1").target.to_str()), "]"))
expect Str.contains(view(update(init(0), 1, "challenge 1")), "Buttons: [next] [help]") and !Str.contains(view(update(init(0), 1, "challenge 1")), "[hint]")
expect Str.contains(view(challenge_play_actions(1, [1])), "Buttons: [hint] [next] [help]")
expect Str.contains(view(challenge_play_perfect(1)), "Buttons: [restart] [reset] [help]") and Str.contains(view(challenge_play_perfect(1)), "Grade S")
expect update(update(init(0), 1, "challenge 1"), 1, Str.concat("guess ", update(init(0), 1, "challenge 1").target.to_str())).round_no == 2
expect challenge_play_actions(1, [1]).score == 100 and challenge_play_actions(1, [1]).correct == 1

## Calculator oracle locked and cleared mid-run; junk is an ERROR
## with zero state change, including capitalised buttons and typed
## snapshot forms (challenge-state / seed-state cannot forge a run).
expect {
    started = update(example(init(0)), 1, "challenge 1")
    locked = update(started, 1, "scale 1000 worsted dk 150 50")
    !started.has_result and lines(started) == []
        and !locked.ok and Str.starts_with(locked.message, "ERROR:") and snapshot(locked) == snapshot(started)
        and !update(started, 1, "example").ok and snapshot(update(started, 1, "example")) == snapshot(started)
}
expect {
    started = update(init(0), 1, "challenge 1")
    junk = update(started, 1, "banana")
    capitalised = update(started, 1, "Challenge")
    forged = update(started, 1, "challenge-state 1 9 1650 3 9 2 0 1 9")
    seeded = update(started, 1, "seed-state 99")
    extra = update(started, 1, "hint please")
    !junk.ok and Str.starts_with(junk.message, "ERROR:") and snapshot(junk) == snapshot(started)
        and !capitalised.ok and snapshot(capitalised) == snapshot(started)
        and !forged.ok and snapshot(forged) == snapshot(started)
        and !seeded.ok and snapshot(seeded) == snapshot(started)
        and !extra.ok and snapshot(extra) == snapshot(started)
}
expect !update(init(0), 1, "answer 9999").ok and !update(init(0), 1, "hint").ok and !update(init(0), 1, "next").ok and snapshot(update(init(0), 1, "next")) == snapshot(init(0))
expect parse_answer("7") == 7 and parse_answer("7 skeins") == 7 and parse_answer("350 grams") == 350 and parse_answer("banana") == 0 and parse_answer("350g") == 0

## Hints are capped and costly: refused free at score 0, charged
## once per round, re-shown with a NOTICE, and never refunded by a
## restart attempt (refused mid-run) or a reset (seed stays burned).
expect {
    started = update(init(0), 1, "challenge 1")
    refused = update(started, 1, "hint")
    !refused.ok and Str.starts_with(refused.message, "ERROR:") and snapshot(refused) == snapshot(started)
}
expect challenge_play_actions(1, [1, 4]).score == 75 and challenge_play_actions(1, [1, 4, 4]).score == 75 and Str.starts_with(challenge_play_actions(1, [1, 4, 4]).message, "NOTICE:")
expect {
    hinted = challenge_play_actions(1, [1, 4])
    restarted = update(hinted, 1, "restart")
    challenged = update(hinted, 1, "challenge 2")
    !restarted.ok and snapshot(restarted) == snapshot(hinted)
        and !challenged.ok and snapshot(challenged) == snapshot(hinted)
        and snapshot(update(hinted, 1, "reset")) == "seed-state 1"
        and !update(update(hinted, 1, "reset"), 1, "challenge 1").ok
}

## Next skips without revealing the answer or paying points; wrong
## answers cost lives with a DANGER warning at one life.
expect {
    skipped = challenge_play_actions(1, [2])
    skipped.round_no == 2 and skipped.score == 0 and skipped.correct == 0
        and !Str.contains(skipped.message, "answer was")
}
expect challenge_play_actions(1, [2, 2]).round_no == 3
expect challenge_play_actions(1, [3]).lives == 2 and Str.contains(view(challenge_play_actions(1, [3, 3])), "DANGER: 1 life left")
expect challenge_play_actions(1, [3, 3, 3]).gmode == 3 and challenge_play_actions(1, [3, 3, 3]).lives == 0

## Win and lose to completion, with every grade reachable in play:
## F skip out, D three correct, C a win with two mistakes,
## B six correct, A eight correct, S perfect. Skipping ahead to the
## high-value rounds cannot win: four late correct scores 810 (B)
## but misses the 6-correct goal and loses.
expect challenge_play_actions(1, [2, 2, 2, 2, 2, 2, 2, 2, 2]).gmode == 3 and challenge_grade(challenge_play_actions(1, [2, 2, 2, 2, 2, 2, 2, 2, 2]).score) == "F"
expect challenge_play_actions(1, [1, 1, 1, 2, 2, 2, 2, 2, 2]).gmode == 3 and challenge_play_actions(1, [1, 1, 1, 2, 2, 2, 2, 2, 2]).score == 330 and challenge_grade(330) == "D"
expect challenge_play_actions(1, [1, 1, 1, 3, 1, 1, 3, 1, 2, 2, 2]).gmode == 2 and challenge_play_actions(1, [1, 1, 1, 3, 1, 1, 3, 1, 2, 2, 2]).score == 790 and challenge_play_actions(1, [1, 1, 1, 3, 1, 1, 3, 1, 2, 2, 2]).correct == 6 and challenge_grade(790) == "C"
expect challenge_play_actions(1, [1, 1, 1, 1, 1, 1, 2, 2, 2]).gmode == 2 and challenge_play_actions(1, [1, 1, 1, 1, 1, 1, 2, 2, 2]).score == 900 and challenge_grade(900) == "B"
expect challenge_play_actions(1, [1, 1, 1, 1, 1, 1, 1, 1, 2]).gmode == 2 and challenge_play_actions(1, [1, 1, 1, 1, 1, 1, 1, 1, 2]).score == 1400 and challenge_grade(1400) == "A"
expect challenge_play_perfect(1).gmode == 2 and challenge_play_perfect(1).score == 1650 and challenge_play_perfect(1).streak == 9 and challenge_play_perfect(1).correct == 9 and challenge_grade(1650) == "S"
expect challenge_play_actions(1, [2, 2, 2, 2, 2, 1, 1, 1, 1]).gmode == 3 and challenge_play_actions(1, [2, 2, 2, 2, 2, 1, 1, 1, 1]).score == 810 and challenge_play_actions(1, [2, 2, 2, 2, 2, 1, 1, 1, 1]).correct == 4
expect challenge_grade(0) == "F" and challenge_grade(300) == "D" and challenge_grade(600) == "C" and challenge_grade(1200) == "A" and challenge_grade(1500) == "S"

## A played seed is burned: restart/next after the end and bare
## challenge all start a fresh seed, the same seed is refused, and
## reset preserves the burn through its seed-state snapshot.
expect update(challenge_play_perfect(1), 1, "next").seed == 2 and update(challenge_play_perfect(1), 1, "next").gmode == 1
expect update(challenge_play_perfect(1), 1, "restart").seed == 2 and update(challenge_play_perfect(1), 1, "restart").round_no == 1 and update(challenge_play_perfect(1), 1, "restart").score == 0
expect !update(challenge_play_perfect(1), 1, "challenge 1").ok and snapshot(update(challenge_play_perfect(1), 1, "challenge 1")) == snapshot(challenge_play_perfect(1))
expect update(challenge_play_perfect(1), 1, "challenge 42").seed == 42 and !update(update(challenge_play_perfect(1), 1, "challenge 42"), 1, "reset").has_result
expect snapshot(update(challenge_play_perfect(1), 1, "reset")) == "seed-state 1" and restore("seed-state 1").seed_hi == 1 and update(restore("seed-state 1"), 1, "challenge").seed == 2 and !update(restore("seed-state 1"), 1, "challenge 1").ok

## Host seed varies the first challenge; seed 0 keeps the legacy
## start and the legacy snapshot byte-for-byte.
expect update(init(42), 1, "challenge").seed == 42 and snapshot(init(42)) == "seed-state 41" and update(restore(snapshot(init(42))), 1, "challenge").seed == 42
expect snapshot(init(0)) == "" and snapshot(example(init(0))) == "scale 1000 worsted dk 150 50" and restore("scale 1000 worsted dk 150 50").has_result and restore("scale 1000 worsted dk 150 50").result.skeins == 7
expect challenge_play_perfect(42).seed == 42 and challenge_play_perfect(42).gmode == 2

## Snapshots: new form carries seed_hi and correct; legacy challenge
## snapshots restore with the seed burned and correct derived; a
## restored live round keeps its target, step, and locked oracle.
expect snapshot(challenge_play_perfect(1)) == "challenge-state 1 9 1650 3 9 2 0 1 9"
expect restore("challenge-state 1 9 1650 3 9 2 0").gmode == 2 and restore("challenge-state 1 9 1650 3 9 2 0").score == 1650 and restore("challenge-state 1 9 1650 3 9 2 0").correct == 9 and update(restore("challenge-state 1 9 1650 3 9 2 0"), 1, "restart").seed == 2
expect restore("challenge-state 1 2 100 3 1 1 0").score == 100 and snapshot(restore("challenge-state 1 2 100 3 1 1 0")) == "challenge-state 1 2 100 3 1 1 0 1 1"
expect restore(snapshot(challenge_play_actions(1, [1]))).score == 100 and restore(snapshot(challenge_play_actions(1, [1]))).correct == 1 and restore(snapshot(challenge_play_actions(1, [1]))).target == challenge_play_actions(1, [1]).target
expect legacy_snapshot(challenge_play_perfect(1)) == "" and challenge_play_perfect(1).round_no == 9 and challenge_play_perfect(1).lives == 3 and challenge_play_perfect(1).hinted == Bool.False
expect restore("challenge-state 1 2 100 3 1 1 0 scale 1000 worsted dk 150 50").has_result and lines(restore("challenge-state 1 2 100 3 1 1 0 scale 1000 worsted dk 150 50")) == []

## Forged snapshots are bounded to reachable states and reset
## safely: inflated score, a win without the goal, correct beyond
## completed rounds, seed_hi below the seed, and seed-state 0.
expect restore("challenge-state 1 9 9999 3 9 2 0 1 9").gmode == 0 and snapshot(restore("challenge-state 1 9 9999 3 9 2 0 1 9")) == ""
expect restore("challenge-state 1 9 0 3 0 2 0 1 9").gmode == 0 and restore("challenge-state 1 2 100 3 1 1 0 1 5").gmode == 0
expect restore("challenge-state 5 1 0 3 0 1 0 2 0").gmode == 0 and restore("seed-state 0").gmode == 0 and snapshot(restore("seed-state 0")) == ""
expect restore("challenge-state 1 9 810 3 4 2 0 1 4").gmode == 0
