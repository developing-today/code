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
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

## While a round runs the previous calculator result is hidden, not
## just paused: a result computed before `play` (the example is
## round 1's exact inputs) must not sit on the panel as the answer.
## The words stay in the model and snapshot and reappear afterwards.
visible_lines : Model -> List(Str)
visible_lines = |model| if model.game_status == 1 { [] } else { lines(model) }

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: List.concat(List.prepend(game_lines(model), goal_line(model)), List.append(visible_lines(model), button_row)), message: model.message, ok: model.ok }

goal_line : Model -> Str
goal_line = |model| "GOAL: clear all 6 rounds (tier ${model.game_tier.to_str()}/3, banked ${model.game_banked.to_str()}) before losing 3 lives - WIN banks your score and raises the tier, LOSE keeps the bank and retries the tier."

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

## game_status: 0 none, 1 playing, 2 won, 3 lost. The prev_* fields
## mirror the game fields for one-step undo; has_prev says whether
## that mirror is live. When no challenge is running (status 0, level
## 0, score 0) the model behaves exactly as the plain calculator did.
Model : {
    words : List(Str),
    message : Str,
    ok : Bool,
    game_level : U64,
    game_score : U64,
    game_lives : U64,
    game_tries : U64,
    game_hints : U64,
    game_streak : U64,
    game_status : U64,
    prev_level : U64,
    prev_score : U64,
    prev_lives : U64,
    prev_tries : U64,
    prev_hints : U64,
    prev_streak : U64,
    prev_status : U64,
    has_prev : Bool,
    game_banked : U64,
    game_tier : U64,
}

init : U64 -> Model
init = |_seed| {
    words: [],
    message: help,
    ok: Bool.True,
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_hints: 0,
    game_streak: 0,
    game_status: 0,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 3,
    prev_tries: 3,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
    game_banked: 0,
    game_tier: 1,
}

button_row = "Buttons: [play] [guess] [hint] [undo] [score] [next] [quit] [reset] [example] [help]"

disclaimer = "Population estimate only - not medical advice."

## Legacy snapshots (no challenge ever started) keep the exact old
## format: the space-joined calculator words. A challenge state
## appends " |game " plus seventeen numbers: level, score, lives,
## tries, hints, streak, status, the seven prev_* mirrors,
## has_prev as 1/0, then banked score and tier (additive: restore
## still accepts the older fifteen-number form, banked 0, tier 1).
snapshot : Model -> Str
snapshot = |model| {
    if model.game_status == 0 and model.game_level == 0 and model.game_score == 0 and model.game_lives == 3 and model.game_tries == 3 and model.game_hints == 0 and model.game_streak == 0 and !model.has_prev and model.game_banked == 0 and model.game_tier == 1 {
        Str.join_with(model.words, " ")
    } else {
        nums = [
            model.game_level.to_str(),
            model.game_score.to_str(),
            model.game_lives.to_str(),
            model.game_tries.to_str(),
            model.game_hints.to_str(),
            model.game_streak.to_str(),
            model.game_status.to_str(),
            model.prev_level.to_str(),
            model.prev_score.to_str(),
            model.prev_lives.to_str(),
            model.prev_tries.to_str(),
            model.prev_hints.to_str(),
            model.prev_streak.to_str(),
            model.prev_status.to_str(),
            if model.has_prev { "1" } else { "0" },
            model.game_banked.to_str(),
            model.game_tier.to_str(),
        ]
        "${Str.join_with(model.words, " ")} |game ${Str.join_with(nums, " ")}"
    }
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

decimal2 : U64 -> Str
decimal2 = |hundredths| {
    part = hundredths % 100
    zero = if part < 10 { "0" } else { "" }
    "${(hundredths / 100).to_str()}.${zero}${part.to_str()}"
}

decimal3 : U64 -> Str
decimal3 = |thousandths| {
    part = thousandths % 1000
    zero = if part < 10 { "00" } else if part < 100 { "0" } else { "" }
    "${(thousandths / 1000).to_str()}.${zero}${part.to_str()}"
}

title = "Body Metrics Calculator"
app_id = "body-metrics-calc"
help = "GOAL: clear all 6 rounds before losing 3 lives. Type play to estimate BMI, BMR and TDEE without the calculator (paused, last result hidden, while a round runs). Guess a whole number with guess 23 or just 23; hint costs 15 points from the round award even at score 0 (max 2 per round, never refunded); undo only takes back a correct guess that advanced you; there is no skip; score shows your standing and grade pace. WIN: type next to bank your score and play the next tier (tighter tolerance, bigger awards, up to tier 3). LOSE: type next to retry the same tier, bank kept. quit asks twice mid-round; reset clears the campaign but keeps your calculator setup, bank and tier. Buttons: [play] [guess] [hint] [undo] [score] [next] [quit] [reset] [example] [help] - every label is the exact command, in any case. Population estimate only - not medical advice. Calculator: bmi 70 175, bmr m 70 175 30, tdee m 70 175 30 moderate."

## Hand-rolled dispatch (mirroring Commands.dispatch) because the
## dispatcher's reset step only receives a seed: reset here must
## keep the calculator setup, bank and tier, so it needs the model.
update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 400) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 400 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Use bmi, bmr or tdee. ${help}" }
    Reset => reset_game(model)
    Example => example(model)
    Submit(words) => apply(model, words)
}

example : Model -> Model
example = |model| {
    if model.game_status == 1 {
        { ..model, ok: Bool.False, message: paused_text(model) }
    } else {
        apply(model, ["bmi", "70", "175"])
    }
}

paused_text : Model -> Str
paused_text = |model| "Calculator paused during round ${model.game_level.to_str()}/6 - guess, hint, undo or quit first. No using the calculator to cheat."

## Button labels are the exact lowercase commands and terminal
## users type in any case, so canonicalise by truly lowercasing the
## command word (and, below, the sex/activity arguments) instead of
## enumerating capitalisations. Stored calculator words are always
## the canonical lowercase forms, so lines/snapshot/restore agree.
lower_str : Str -> Str
lower_str = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

canon_cmd : Str -> Str
canon_cmd = |cmd| match lower_str(cmd) {
    "play" | "start" | "begin" => "play"
    "next" | "again" => "next"
    "guess" => "guess"
    "hint" | "clue" => "hint"
    "undo" => "undo"
    "quit" | "stop" | "exit" | "leave" | "giveup" => "quit"
    "score" | "scores" | "status" | "standing" => "score"
    "skip" | "pass" => "skip"
    other => other
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    cmd = canon_cmd(Commands.arg(words, 0))
    single = List.len(words) == 1
    if cmd == "give" and lower_str(Commands.arg(words, 1)) == "up" and List.len(words) == 2 {
        quit_game(model)
    } else if (cmd == "play" or cmd == "next" or cmd == "hint" or cmd == "undo" or cmd == "quit" or cmd == "score" or cmd == "skip" or cmd == "help" or cmd == "example" or cmd == "reset") and !single {
        { ..model, ok: Bool.False, message: "Type just ${cmd} on its own." }
    } else if cmd == "play" {
        play_game(model)
    } else if cmd == "next" {
        next_game(model)
    } else if cmd == "guess" {
        if List.len(words) == 2 {
            guess_game(model, Commands.arg(words, 1))
        } else if model.game_status == 1 {
            { ..model, ok: Bool.True, message: "Guess one whole number, like guess 23. ${status_text(model)}" }
        } else {
            { ..model, ok: Bool.False, message: "No challenge running. Type play first, then guess a whole number like guess 23." }
        }
    } else if cmd == "hint" {
        hint_game(model)
    } else if cmd == "undo" {
        undo_game(model)
    } else if cmd == "quit" {
        quit_game(model)
    } else if cmd == "skip" {
        if model.game_status == 1 {
            { ..model, ok: Bool.False, message: "No skipping - that would reveal the answer for free. Guess, hint, undo a correct guess, or quit." }
        } else {
            { ..model, ok: Bool.False, message: "No challenge running. Type play to start; there is no skip." }
        }
    } else if cmd == "score" {
        { ..model, ok: Bool.True, message: status_text(model) }
    } else if cmd == "help" {
        { ..model, ok: Bool.True, message: help }
    } else if cmd == "example" {
        example(model)
    } else if cmd == "reset" {
        reset_game(model)
    } else if model.game_status == 1 and (cmd == "bmi" or cmd == "bmr" or cmd == "tdee") {
        { ..model, ok: Bool.False, message: paused_text(model) }
    } else if model.game_status == 1 and single and is_number(cmd) {
        guess_game(model, cmd)
    } else if single and is_number(cmd) {
        { ..model, ok: Bool.False, message: "No challenge running, so ${cmd} is not a guess yet. Type play first, or bmi 70 175 for the calculator." }
    } else if cmd == "bmi" {
        apply_bmi(model, words)
    } else if cmd == "bmr" {
        apply_bmr(model, words)
    } else if cmd == "tdee" {
        apply_tdee(model, words)
    } else {
        { ..model, ok: Bool.False, message: "Try bmi 70 175, bmr m 70 175 30 or tdee m 70 175 30 moderate - or type play for the challenge." }
    }
}

apply_bmi : Model, List(Str) -> Model
apply_bmi = |model, words| {
    kg = Portions.amount(Commands.arg(words, 1), 1)
    cm = Portions.amount(Commands.arg(words, 2), 0)
    if List.len(words) != 3 {
        { ..model, ok: Bool.False, message: "Enter bmi, then weight in kilograms and height in centimetres." }
    } else if kg == Portions.invalid or kg < 1 or kg > 10000 {
        { ..model, ok: Bool.False, message: "Enter a weight above 0 and at most 1000 kilograms, up to one decimal place." }
    } else if cm == Portions.invalid or cm < 50 or cm > 300 {
        { ..model, ok: Bool.False, message: "Enter a height from 50 to 300 centimetres, whole numbers only." }
    } else {
        { ..model, words: ["bmi", Commands.arg(words, 1), Commands.arg(words, 2)], ok: Bool.True, message: "BMI computed." }
    }
}

sex_name : Str -> Str
sex_name = |sex| match lower_str(sex) {
    "m" | "male" => "m"
    "f" | "female" => "f"
    other => other
}

activity_name : Str -> Str
activity_name = |level| match lower_str(level) {
    "sedentary" => "sedentary"
    "light" => "light"
    "moderate" => "moderate"
    "active" => "active"
    "athlete" => "athlete"
    other => other
}

valid_person : List(Str), U64 -> Bool
valid_person = |words, count| {
    sex = sex_name(Commands.arg(words, 1))
    kg = Portions.amount(Commands.arg(words, 2), 1)
    cm = Portions.amount(Commands.arg(words, 3), 0)
    age = Portions.amount(Commands.arg(words, 4), 0)
    List.len(words) == count
    and (sex == "m" or sex == "f")
    and kg != Portions.invalid
    and kg >= 1
    and kg <= 10000
    and cm != Portions.invalid
    and cm >= 50
    and cm <= 300
    and age != Portions.invalid
    and age >= 1
    and age <= 120
}

## The per-field ranges alone admit combinations whose Mifflin-St
## Jeor result is not positive (0.1 kg, 50 cm, age 120); those are
## rejected here, after the range check, so the previous result
## stays intact instead of an underflowed U64 being displayed.
apply_bmr : Model, List(Str) -> Model
apply_bmr = |model, words| {
    if !valid_person(words, 5) {
        { ..model, ok: Bool.False, message: "Enter bmr, then m or f, weight in kilograms, height in centimetres and age in years." }
    } else if bmr_hundredths(words) == 0 {
        { ..model, ok: Bool.False, message: "That combination gives no positive BMR estimate - check the weight, height and age." }
    } else {
        { ..model, words: ["bmr", sex_name(Commands.arg(words, 1)), Commands.arg(words, 2), Commands.arg(words, 3), Commands.arg(words, 4)], ok: Bool.True, message: "BMR computed." }
    }
}

apply_tdee : Model, List(Str) -> Model
apply_tdee = |model, words| {
    if !valid_person(words, 6) or activity_factor(activity_name(Commands.arg(words, 5))) == 0 {
        { ..model, ok: Bool.False, message: "Enter tdee, then m or f, weight, height, age, and an activity level: sedentary, light, moderate, active or athlete." }
    } else if bmr_hundredths(words) == 0 {
        { ..model, ok: Bool.False, message: "That combination gives no positive BMR estimate - check the weight, height and age." }
    } else {
        { ..model, words: ["tdee", sex_name(Commands.arg(words, 1)), Commands.arg(words, 2), Commands.arg(words, 3), Commands.arg(words, 4), activity_name(Commands.arg(words, 5))], ok: Bool.True, message: "TDEE computed." }
    }
}

## Activity multipliers in thousandths (the standard Mifflin-St Jeor
## activity factors): sedentary 1.2, light 1.375, moderate 1.55,
## active 1.725, athlete 1.9. Zero marks an unknown level.
activity_factor : Str -> U64
activity_factor = |level| match level {
    "sedentary" => 1200
    "light" => 1375
    "moderate" => 1550
    "active" => 1725
    "athlete" => 1900
    _ => 0
}

## Mifflin-St Jeor BMR in hundredths of a kilocalorie:
## men 10w + 6.25h - 5a + 5; women 10w + 6.25h - 5a - 161, with the
## weight in tenths of a kilogram (10 * w is then exactly the tenths
## value) and the height in whole centimetres.
bmr_hundredths : List(Str) -> U64
bmr_hundredths = |words| {
    kg = Portions.amount(Commands.arg(words, 2), 1)
    cm = Portions.amount(Commands.arg(words, 3), 0)
    age = Portions.amount(Commands.arg(words, 4), 0)
    male = sex_name(Commands.arg(words, 1)) == "m"
    gross = kg * 100 + 625 * cm + (if male { 500 } else { 0 })
    deduction = 500 * age + (if male { 0 } else { 16100 })
    ## Saturating: never underflow U64; zero marks "no positive
    ## estimate" and apply_bmr/apply_tdee refuse to store it.
    if gross > deduction { gross - deduction } else { 0 }
}

lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else if Commands.arg(model.words, 0) == "bmi" {
        bmi_lines(model.words)
    } else if Commands.arg(model.words, 0) == "bmr" {
        bmr_lines(model.words)
    } else {
        tdee_lines(model.words)
    }
}

bmi_lines : List(Str) -> List(Str)
bmi_lines = |words| {
    kg = Portions.amount(Commands.arg(words, 1), 1)
    cm = Portions.amount(Commands.arg(words, 2), 0)
    tenths = (kg * 10000 + (cm * cm) / 2) / (cm * cm)
    category = if tenths < 185 {
        "Category: underweight (below 18.5)"
    } else if tenths < 250 {
        "Category: healthy range (18.5 to 24.9)"
    } else if tenths < 300 {
        "Category: overweight (25.0 to 29.9)"
    } else {
        "Category: obese (30.0 and above)"
    }
    ["BMI: ${decimal1(tenths)}", category, "Population estimate only - not medical advice."]
}

bmr_lines : List(Str) -> List(Str)
bmr_lines = |words| {
    bmr = bmr_hundredths(words)
    kcal = (bmr + 50) / 100
    ["BMR: ${kcal.to_str()} kcal/day", "Mifflin-St Jeor estimate - population estimate only, not medical advice."]
}

tdee_lines : List(Str) -> List(Str)
tdee_lines = |words| {
    bmr = bmr_hundredths(words)
    factor = activity_factor(Commands.arg(words, 5))
    kcal = (bmr * factor + 50000) / 100000
    [
        "TDEE: ${kcal.to_str()} kcal/day",
        "BMR x ${Commands.arg(words, 5)} activity factor - population estimate only, not medical advice.",
    ]
}

## --- Challenge mode -------------------------------------------------
## Six deterministic estimation rounds. Answers and tolerances are in
## guess units (whole BMI points, whole kcal). Hand arithmetic:
## 1) 70 / 1.75^2 = 22.86 -> 23, tolerance 2.
## 2) 95 / 1.80^2 = 29.32 -> 29, tolerance 2.
## 3) 700 + 1093.75 - 150 + 5 = 1648.75 -> 1649, tolerance 165 (10%).
## 4) 600 + 1031.25 - 225 - 161 = 1245.25 -> 1245, tolerance 62 (5%).
## 5) BMR 800 + 1125 - 200 + 5 = 1730; x1.55 = 2681.5 -> 2682,
##    tolerance 134 (5%).
## 6) BMR 550 + 1000 - 125 - 161 = 1264; x1.725 = 2180.4 -> 2180,
##    tolerance 65 (3%).
Round : { prompt : Str, answer : U64, tol : U64, hint1 : Str }

round_info : U64 -> Round
round_info = |level| match level {
    1 => { prompt: "Estimate the BMI of a person weighing 70 kg at 175 cm.", answer: 23, tol: 2, hint1: "BMI = kg / (height in metres)^2, so divide 70 by 1.75 x 1.75." }
    2 => { prompt: "Estimate the BMI of a person weighing 95 kg at 180 cm.", answer: 29, tol: 2, hint1: "BMI = kg / (height in metres)^2, so divide 95 by 1.80 x 1.80." }
    3 => { prompt: "Estimate the BMR (kcal/day) of a 30-year-old man, 70 kg, 175 cm.", answer: 1649, tol: 165, hint1: "Mifflin-St Jeor for men: 10 x kg + 6.25 x cm - 5 x age + 5." }
    4 => { prompt: "Estimate the BMR (kcal/day) of a 45-year-old woman, 60 kg, 165 cm.", answer: 1245, tol: 62, hint1: "Mifflin-St Jeor for women: 10 x kg + 6.25 x cm - 5 x age - 161." }
    5 => { prompt: "Estimate the TDEE (kcal/day) of a 40-year-old man, 80 kg, 180 cm, moderate activity (factor 1.55).", answer: 2682, tol: 134, hint1: "Work out his BMR first (10 x kg + 6.25 x cm - 5 x age + 5), then multiply by 1.55." }
    _ => { prompt: "Estimate the TDEE (kcal/day) of a 25-year-old woman, 55 kg, 160 cm, active (factor 1.725).", answer: 2180, tol: 65, hint1: "Work out her BMR first (10 x kg + 6.25 x cm - 5 x age - 161), then multiply by 1.725." }
}

## Tolerance shrinks per tier (tier 2: three quarters, tier 3:
## half, at least 1) while awards grow - see award_for.
tol_for : U64, U64 -> U64
tol_for = |level, tier| {
    base = round_info(level).tol
    shrunk = if tier >= 3 { base / 2 } else if tier == 2 { base * 3 / 4 } else { base }
    if shrunk < 1 { 1 } else { shrunk }
}

prompt_of : U64, U64 -> Str
prompt_of = |level, tier| {
    final = if level == 6 { "Final round! " } else { "" }
    "Round ${level.to_str()}/6: ${final}Tier ${tier.to_str()}. ${round_info(level).prompt} Guess a whole number; within ${tol_for(level, tier).to_str()} counts. ${disclaimer}"
}

danger_of : Model -> Str
danger_of = |model| {
    if model.game_status == 1 and model.game_lives == 1 and model.game_tries == 1 {
        "DANGER: last life and last try!"
    } else if model.game_status == 1 and model.game_lives == 1 {
        "DANGER: last life!"
    } else if model.game_status == 1 and model.game_tries == 1 {
        "DANGER: last try this round!"
    } else {
        ""
    }
}

## Score grade against the tier's flawless maximum.
grade_for : U64, U64 -> Str
grade_for = |score, tier| {
    pct = score * 100 / max_win(tier)
    if pct >= 95 { "S" } else if pct >= 85 { "A" } else if pct >= 70 { "B" } else if pct >= 55 { "C" } else if pct >= 40 { "D" } else { "F" }
}

win_text : Model -> Str
win_text = |model| "YOU WIN! Grade ${grade_for(model.game_score, model.game_tier)}. Final score: ${model.game_score.to_str()}. Type next to bank ${model.game_score.to_str()} points (banked ${model.game_banked.to_str()} so far) and play tier ${(if model.game_tier >= 3 { 3 } else { model.game_tier + 1 }).to_str()} - tighter tolerance, bigger awards. ${disclaimer}"

lost_text : Model -> Str
lost_text = |model| "GAME OVER - LOSE. Grade ${grade_for(model.game_score, model.game_tier)}. The answer was ${round_info(model.game_level).answer.to_str()}. Final score: ${model.game_score.to_str()}; banked ${model.game_banked.to_str()} kept. Type next to retry tier ${model.game_tier.to_str()}. ${disclaimer}"

quit_text : Model -> Str
quit_text = |model| "Left the challenge with score ${model.game_score.to_str()} (banked ${model.game_banked.to_str()}, tier ${model.game_tier.to_str()} kept). Calculator available again; type play to start again."

## Deterministic message for a game state, used by the score command
## and by restore, so a restored challenge reads the same as a fresh
## one in the same state.
status_text : Model -> Str
status_text = |model| {
    if model.game_status == 1 {
        danger = danger_of(model)
        if danger == "" { prompt_of(model.game_level, model.game_tier) } else { "${prompt_of(model.game_level, model.game_tier)} ${danger}" }
    } else if model.game_status == 2 {
        win_text(model)
    } else if model.game_status == 3 {
        lost_text(model)
    } else if model.game_level > 0 or model.game_score > 0 {
        quit_text(model)
    } else {
        "No challenge running. Type play to start the 6-round estimation challenge at tier ${model.game_tier.to_str()} (banked ${model.game_banked.to_str()}). Score: 0."
    }
}

game_lines : Model -> List(Str)
game_lines = |model| {
    if model.game_status == 1 {
        base = [
            "Round ${model.game_level.to_str()}/6  Tier: ${model.game_tier.to_str()}/3  Score: ${model.game_score.to_str()}  Banked: ${model.game_banked.to_str()}  Lives: ${model.game_lives.to_str()}  Tries: ${model.game_tries.to_str()}  Streak: ${model.game_streak.to_str()}  Hints: ${model.game_hints.to_str()}/2",
            "${round_info(model.game_level).prompt} Within ${tol_for(model.game_level, model.game_tier).to_str()} counts; each hint costs 15 points from the round award.",
            disclaimer,
        ]
        danger = danger_of(model)
        if danger == "" { base } else { List.append(base, danger) }
    } else if model.game_status == 2 {
        ["YOU WIN! Grade ${grade_for(model.game_score, model.game_tier)}  Final score: ${model.game_score.to_str()}  Banked: ${model.game_banked.to_str()}", "Type next to bank this score and play the harder tier.", disclaimer]
    } else if model.game_status == 3 {
        [
            "GAME OVER - LOSE. Grade ${grade_for(model.game_score, model.game_tier)}  Final score: ${model.game_score.to_str()}  Banked: ${model.game_banked.to_str()} kept",
            "The answer was ${round_info(model.game_level).answer.to_str()}.",
            "Type next to retry this tier.",
            disclaimer,
        ]
    } else if model.game_score > 0 or model.game_level > 0 {
        ["Challenge score: ${model.game_score.to_str()}  Banked: ${model.game_banked.to_str()}  Tier: ${model.game_tier.to_str()}/3 (type play to start again)"]
    } else {
        []
    }
}

save_prev : Model -> Model
save_prev = |model| {
    ..model,
    prev_level: model.game_level,
    prev_score: model.game_score,
    prev_lives: model.game_lives,
    prev_tries: model.game_tries,
    prev_hints: model.game_hints,
    prev_streak: model.game_streak,
    prev_status: model.game_status,
    has_prev: Bool.True,
}

start_campaign : Model, U64, U64 -> Model
start_campaign = |model, banked, tier| {
    ..model,
    ok: Bool.True,
    message: prompt_of(1, tier),
    game_level: 1,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_hints: 0,
    game_streak: 0,
    game_status: 1,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 3,
    prev_tries: 3,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
    game_banked: banked,
    game_tier: tier,
}

play_game : Model -> Model
play_game = |model| {
    if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/6 first - guess, hint, undo or quit." }
    } else if model.game_status == 2 {
        { ..model, ok: Bool.False, message: "YOU WIN already - type next to bank ${model.game_score.to_str()} points and play the harder tier; play would forfeit the unbanked score." }
    } else if model.game_status == 3 {
        { ..model, ok: Bool.False, message: "GAME OVER - type next to retry tier ${model.game_tier.to_str()} (banked ${model.game_banked.to_str()} kept), or reset to clear the campaign." }
    } else {
        start_campaign(model, model.game_banked, model.game_tier)
    }
}

## Next is the only way onward from a finished campaign: a win
## banks its score and raises the tier (tighter tolerance, bigger
## awards, capped at tier 3); a loss retries the same tier with
## the bank intact, so losing cannot farm banked points.
next_game : Model -> Model
next_game = |model| {
    if model.game_status == 2 {
        tier = if model.game_tier >= 3 { 3 } else { model.game_tier + 1 }
        banked = model.game_banked + model.game_score
        fresh = start_campaign(model, banked, tier)
        { ..fresh, message: "Banked ${model.game_score.to_str()} points (banked total ${banked.to_str()}). Tier ${tier.to_str()}: tighter tolerance, bigger awards. ${prompt_of(1, tier)}" }
    } else if model.game_status == 3 {
        fresh = start_campaign(model, model.game_banked, model.game_tier)
        { ..fresh, message: "Retrying tier ${model.game_tier.to_str()} (banked ${model.game_banked.to_str()} kept). ${prompt_of(1, model.game_tier)}" }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/6 first - next only banks a win or retries a loss." }
    } else {
        { ..model, ok: Bool.False, message: "No finished campaign to advance - type play to start at tier ${model.game_tier.to_str()}." }
    }
}

## Reset clears the campaign but keeps the setup: calculator words,
## banked score and tier all survive. A win must be banked with
## next first, so reset cannot silently forfeit (or farm) it.
reset_game : Model -> Model
reset_game = |model| {
    if model.game_status == 2 {
        { ..model, ok: Bool.False, message: "YOU WIN - type next to bank ${model.game_score.to_str()} points before resetting." }
    } else {
        {
            ..model,
            ok: Bool.True,
            message: "Reset: campaign cleared; calculator setup, banked ${model.game_banked.to_str()} and tier ${model.game_tier.to_str()} kept. Type play to start, or bmi 70 175 for the calculator.",
            game_level: 0,
            game_score: 0,
            game_lives: 3,
            game_tries: 3,
            game_hints: 0,
            game_streak: 0,
            game_status: 0,
            prev_level: 0,
            prev_score: 0,
            prev_lives: 3,
            prev_tries: 3,
            prev_hints: 0,
            prev_streak: 0,
            prev_status: 0,
            has_prev: Bool.False,
        }
    }
}

## Quitting mid-round is two-step: the first quit only warns (the
## warning message itself is the pending state, so any other
## command, a snapshot restore, or a reset cancels it), the second
## consecutive quit leaves. Quitting after a loss is immediate;
## quitting after a win is refused so the unbanked score cannot be
## forfeited by accident - next banks it first.
## Actually leaving clears the undo mirror, so quit-then-undo
## cannot resurrect the campaign.
quit_game : Model -> Model
quit_game = |model| {
    if model.game_status == 0 {
        { ..model, ok: Bool.False, message: "No challenge running. Type play to start." }
    } else if model.game_status == 2 {
        { ..model, ok: Bool.False, message: "YOU WIN - type next to bank ${model.game_score.to_str()} points and play the harder tier before leaving." }
    } else if model.game_status == 1 and !Str.starts_with(model.message, "Quit?") {
        { ..model, ok: Bool.False, message: "Quit? Type quit again to leave round ${model.game_level.to_str()}/6 - campaign progress will be lost (score ${model.game_score.to_str()} stays on the panel, calculator result is kept). Guess or hint to keep playing." }
    } else {
        left = { ..model, ok: Bool.True, game_status: 0, has_prev: Bool.False }
        { ..left, message: quit_text(left) }
    }
}

## Undo only takes back a correct guess that advanced a round
## (prev_level < game_level): score and streak revert, nothing is
## gained by replaying it. Wrong guesses and hints reveal
## information (direction, formula, range), so undoing them would
## refund tries/hints for knowledge already seen and allow
## guess-undo-guess probing; a loss reveals the answer, so undo
## must never resurrect a finished or quit campaign either.
undo_game : Model -> Model
undo_game = |model| {
    if model.game_status == 2 or model.game_status == 3 {
        { ..model, ok: Bool.False, message: "The challenge is over - undo cannot take it back. Type next to play again." }
    } else if model.game_status != 1 or !model.has_prev or model.prev_level >= model.game_level {
        { ..model, ok: Bool.False, message: "Nothing to undo. Undo only takes back a correct guess that advanced you; wrong guesses and hints reveal information, so their cost stays." }
    } else {
        restored = {
            ..model,
            game_level: model.prev_level,
            game_score: model.prev_score,
            game_lives: model.prev_lives,
            game_tries: model.prev_tries,
            game_hints: model.prev_hints,
            game_streak: model.prev_streak,
            game_status: model.prev_status,
            has_prev: Bool.False,
            ok: Bool.True,
        }
        { ..restored, message: "Undone. ${status_text(restored)}" }
    }
}

## Body of hint `which` (1 = formula, 2 = range) for a round.
## Shared by hint_game and restore, so a paid hint is shown again
## after a snapshot restore instead of being silently dropped.
## Every answer exceeds twice its tolerance, so the range's lower
## bound cannot underflow.
hint_body : U64, U64, U64 -> Str
hint_body = |level, which, tier| {
    info = round_info(level)
    tol = tol_for(level, tier)
    if which <= 1 {
        info.hint1
    } else {
        "The answer is between ${(info.answer - 2 * tol).to_str()} and ${(info.answer + 2 * tol).to_str()}."
    }
}

hint_game : Model -> Model
hint_game = |model| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "No challenge running. Type play first, then hint." }
    } else if model.game_hints >= 2 {
        { ..model, ok: Bool.False, message: "No hints left this round (2/2 used). Guess or quit." }
    } else {
        base = save_prev(model)
        which = model.game_hints + 1
        { ..base, ok: Bool.True, game_hints: which, message: "Hint ${which.to_str()}/2 (-15 points from this round award, even at score 0, never refunded): ${hint_body(model.game_level, which, model.game_tier)}" }
    }
}

## Award for a correct guess: 100 per round level, plus a streak
## bonus of 10 per streak beyond the first, minus 15 per hint used
## this round (charged against the award, so a hint is never free
## even at score 0; the smallest gross is 100, so no floor is
## needed), scaled by tier (x1, x1.25, x1.5). A flawless tier-1
## run awards 100 + 200 + 310 + 420 + 530 + 640 = 2200; tier 2
## awards 2749 and tier 3 awards 3300.
award_for : Model -> U64
award_for = |model| {
    streak_bonus = if model.game_streak > 0 { 10 * (model.game_streak - 1) } else { 0 }
    gross = 100 * model.game_level + streak_bonus
    hint_cost = 15 * model.game_hints
    (gross - hint_cost) * (75 + 25 * model.game_tier) / 100
}

guess_game : Model, Str -> Model
guess_game = |model, text| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "No challenge running. Type play first, then guess a whole number." }
    } else {
        match parse_u64(text) {
            Err(_) => { ..model, ok: Bool.False, message: "Guesses are whole numbers only, like guess 23. No try used." }
            Ok(guess) => {
                if guess == 0 or guess > 10000 {
                    { ..model, ok: Bool.False, message: "Guesses run from 1 to 10000 (BMI points or kcal/day). No try used." }
                } else {
                info = round_info(model.game_level)
                base = save_prev(model)
                diff = if guess >= info.answer { guess - info.answer } else { info.answer - guess }
                if diff <= tol_for(model.game_level, model.game_tier) {
                    award = award_for(model)
                    new_score = model.game_score + award
                    if model.game_level >= 6 {
                        won = {
                            ..base,
                            ok: Bool.True,
                            game_score: new_score,
                            game_streak: model.game_streak + 1,
                            game_hints: 0,
                            game_tries: 3,
                            game_status: 2,
                        }
                        { ..won, message: win_text(won) }
                    } else {
                        {
                            ..base,
                            ok: Bool.True,
                            game_level: model.game_level + 1,
                            game_score: new_score,
                            game_streak: model.game_streak + 1,
                            game_hints: 0,
                            game_tries: 3,
                            message: "Correct! +${award.to_str()} points. ${prompt_of(model.game_level + 1, model.game_tier)}",
                        }
                    }
                } else {
                    direction = if guess < info.answer { "higher" } else { "lower" }
                    if model.game_tries > 1 {
                        tries_left = model.game_tries - 1
                        danger = if tries_left == 1 {
                            " DANGER: last try this round!"
                        } else if model.game_lives == 1 {
                            " DANGER: last life!"
                        } else {
                            ""
                        }
                        {
                            ..base,
                            ok: Bool.False,
                            game_tries: tries_left,
                            message: "Not quite - aim ${direction}. Tries left: ${tries_left.to_str()}.${danger}",
                        }
                    } else if model.game_lives > 1 {
                        lives_left = model.game_lives - 1
                        danger = if lives_left == 1 { " DANGER: last life!" } else { "" }
                        {
                            ..base,
                            ok: Bool.False,
                            game_lives: lives_left,
                            game_tries: 3,
                            game_streak: 0,
                            message: "Out of tries - aim ${direction}. You lose a life; lives left: ${lives_left.to_str()}, tries reset to 3.${danger} ${prompt_of(model.game_level, model.game_tier)}",
                        }
                    } else {
                        lost = {
                            ..base,
                            ok: Bool.False,
                            game_lives: 0,
                            game_tries: 0,
                            game_streak: 0,
                            game_status: 3,
                        }
                        { ..lost, message: lost_text(lost) }
                    }
                }
                }
            }
        }
    }
}

is_number : Str -> Bool
is_number = |text| match parse_u64(text) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

parse_u64 : Str -> Try(U64, [BadUint])
parse_u64 = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len == 0 or len > 18 {
        Err(BadUint)
    } else {
        res = List.fold(bytes, { value: 0, ok: Bool.True }, |acc, b| {
            if !acc.ok or b < 48 or b > 57 {
                { ..acc, ok: Bool.False }
            } else {
                { value: acc.value * 10 + (b - 48).to_u64(), ok: Bool.True }
            }
        })
        if res.ok { Ok(res.value) } else { Err(BadUint) }
    }
}

restore_tool : Str -> Model
restore_tool = |text| if Str.starts_with(text, "bmi ") or Str.starts_with(text, "bmr ") or Str.starts_with(text, "tdee ") { update(init(0), 1, text) } else { init(0) }

## Snapshot number at an index, or a sentinel far outside every
## valid range so malformed snapshots fall back to init.
num_at : List(Str), U64 -> U64
num_at = |parts, idx| match parse_u64(Commands.arg(parts, idx)) {
    Ok(value) => value
    Err(_) => 999999
}

## Score bounds per tier. Maxima are cumulative flawless awards
## (tier 1: 100, +200, +310, +420, +530, then +640 = 2200; tier 2
## x1.25 = 2749; tier 3 x1.5 = 3300). Floors are cumulative
## minimum awards (2 hints, no streak bonus) for the rounds
## already cleared. Bounds tampered snapshots to reachable states.
max_score_before : U64, U64 -> U64
max_score_before = |level, tier| {
    if tier >= 3 {
        match level {
            0 => 0
            1 => 0
            2 => 150
            3 => 450
            4 => 915
            5 => 1545
            _ => 2340
        }
    } else if tier == 2 {
        match level {
            0 => 0
            1 => 0
            2 => 125
            3 => 375
            4 => 762
            5 => 1287
            _ => 1949
        }
    } else {
        match level {
            0 => 0
            1 => 0
            2 => 100
            3 => 300
            4 => 610
            5 => 1030
            _ => 1560
        }
    }
}

min_score_before : U64, U64 -> U64
min_score_before = |level, tier| {
    if tier >= 3 {
        match level {
            0 => 0
            1 => 0
            2 => 105
            3 => 360
            4 => 765
            5 => 1320
            _ => 2025
        }
    } else if tier == 2 {
        match level {
            0 => 0
            1 => 0
            2 => 87
            3 => 299
            4 => 636
            5 => 1098
            _ => 1685
        }
    } else {
        match level {
            0 => 0
            1 => 0
            2 => 70
            3 => 240
            4 => 510
            5 => 880
            _ => 1350
        }
    }
}

max_win : U64 -> U64
max_win = |tier| if tier >= 3 { 3300 } else if tier == 2 { 2749 } else { 2200 }

min_win : U64 -> U64
min_win = |tier| if tier >= 3 { 2880 } else if tier == 2 { 2397 } else { 1920 }

restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, " |game ")
    if List.len(parts) == 1 {
        restore_tool(text)
    } else if List.len(parts) != 2 {
        init(0)
    } else {
        nums = Str.split_on(Commands.arg(parts, 1), " ")
        level = num_at(nums, 0)
        score = num_at(nums, 1)
        lives = num_at(nums, 2)
        tries = num_at(nums, 3)
        hints = num_at(nums, 4)
        streak = num_at(nums, 5)
        status = num_at(nums, 6)
        p_level = num_at(nums, 7)
        p_score = num_at(nums, 8)
        p_lives = num_at(nums, 9)
        p_tries = num_at(nums, 10)
        p_hints = num_at(nums, 11)
        p_streak = num_at(nums, 12)
        p_status = num_at(nums, 13)
        p_flag = num_at(nums, 14)
        ## Additive bank/tier: fifteen-number snapshots from before
        ## banking restore as banked 0, tier 1.
        banked = if List.len(nums) == 17 { num_at(nums, 15) } else { 0 }
        tier = if List.len(nums) == 17 { num_at(nums, 16) } else { 1 }
        canonical = List.all(nums, |n| match parse_u64(n) {
            Ok(value) => value.to_str() == n
            Err(_) => Bool.False
        })
        base = restore_tool(Commands.arg(parts, 0))
        words_ok = Commands.arg(parts, 0) == "" or !List.is_empty(base.words)
        ## Reachable-state validation, not just ranges: a playing
        ## state has a round, a life and a try; a win is round 6
        ## with tries/hints reset and a score between the minimum
        ## and flawless win; a loss has no lives/tries/streak; an
        ## idle state is either untouched or a quit campaign (the
        ## legacy quit-after-win shape is the only idle state that
        ## may hold a full win score); scores sit between the
        ## floor and ceiling the cleared rounds can have awarded;
        ## a live undo mirror exists only while playing and is the
        ## state just before the last guess/hint, at this round or
        ## the one before it, with no higher score. Anything else
        ## falls back to init instead of underflowing or leaking.
        win_quit_shape = level == 6 and tries == 3 and hints == 0 and streak >= 1 and lives >= 1 and score <= max_win(tier)
        valid = (List.len(nums) == 15 or List.len(nums) == 17)
            and canonical
            and words_ok
            and level <= 6
            and lives <= 3
            and tries <= 3
            and hints <= 2
            and streak <= 6
            and status <= 3
            and p_level <= 6
            and p_lives <= 3
            and p_tries <= 3
            and p_hints <= 2
            and p_streak <= 6
            and p_status <= 3
            and p_flag <= 1
            and tier >= 1
            and tier <= 3
            and banked <= 900000
            and score >= (if status == 2 { min_win(tier) } else { min_score_before(level, tier) })
            and score <= (if status == 2 { max_win(tier) } else if status == 0 and win_quit_shape { max_win(tier) } else { max_score_before(level, tier) })
            and (status != 1 or (level >= 1 and lives >= 1 and tries >= 1 and streak < level))
            and (status != 2 or (level == 6 and lives >= 1 and tries == 3 and hints == 0 and streak >= 1))
            and (status != 3 or (level >= 1 and lives == 0 and tries == 0 and streak == 0))
            and (status != 0 or (if level == 0 { score == 0 and lives == 3 and tries == 3 and hints == 0 and streak == 0 } else { (lives >= 1 or (tries == 0 and streak == 0)) and streak <= level }))
            and (p_flag == 0 or (status == 1 and p_status == 1 and p_level >= 1 and p_lives >= 1 and p_tries >= 1 and p_streak < p_level and p_score >= min_score_before(p_level, tier) and p_score <= max_score_before(p_level, tier) and p_score <= score and (p_level == level or p_level + 1 == level)))
        if !valid {
            init(0)
        } else {
            restored = {
                ..base,
                game_level: level,
                game_score: score,
                game_lives: lives,
                game_tries: tries,
                game_hints: hints,
                game_streak: streak,
                game_status: status,
                prev_level: p_level,
                prev_score: p_score,
                prev_lives: p_lives,
                prev_tries: p_tries,
                prev_hints: p_hints,
                prev_streak: p_streak,
                prev_status: p_status,
                has_prev: p_flag == 1,
                game_banked: banked,
                game_tier: tier,
                ok: status != 3,
            }
            paid_hints = if status == 1 and hints == 1 {
                " Paid hint 1/2: ${hint_body(level, 1, tier)}"
            } else if status == 1 and hints == 2 {
                " Paid hints: ${hint_body(level, 1, tier)} ${hint_body(level, 2, tier)}"
            } else {
                ""
            }
            { ..restored, message: "${status_text(restored)}${paid_hints}" }
        }
    }
}

## Oracles: hand arithmetic. BMI for 70 kg at 175 cm is 70 / 1.75^2 =
## 22.857, displayed 22.9, in the healthy range. Mifflin-St Jeor for a
## 30-year-old man at 70 kg and 175 cm: 700 + 1093.75 - 150 + 5 =
## 1648.75, displayed 1649 kcal; for a woman the -161 constant gives
## 1482.75, displayed 1483. TDEE at the moderate factor 1.55 is
## 1648.75 * 1.55 = 2555.6, displayed 2556.
expect lines(example(init(0))) == ["BMI: 22.9", "Category: healthy range (18.5 to 24.9)", "Population estimate only - not medical advice."]
expect lines(update(init(0), 1, "bmi 50 175")) == ["BMI: 16.3", "Category: underweight (below 18.5)", "Population estimate only - not medical advice."]
expect lines(update(init(0), 1, "bmr m 70 175 30")) == ["BMR: 1649 kcal/day", "Mifflin-St Jeor estimate - population estimate only, not medical advice."]
expect lines(update(init(0), 1, "bmr f 70 175 30")) == ["BMR: 1483 kcal/day", "Mifflin-St Jeor estimate - population estimate only, not medical advice."]
expect lines(update(init(0), 1, "tdee m 70 175 30 moderate")) == ["TDEE: 2556 kcal/day", "BMR x moderate activity factor - population estimate only, not medical advice."]
expect !update(init(0), 1, "bmi 70 0").ok
expect !update(init(0), 1, "bmr x 70 175 30").ok
expect !update(init(0), 1, "tdee m 70 175 30 extreme").ok
expect !update(init(0), 1, "bmr m 70 175 0").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "tdee m 70 175 30 moderate"))) == update(init(0), 1, "tdee m 70 175 30 moderate")
expect Str.contains(records(update(init(0), 1, "bmr m 70 175 30")), "BMR: 1649 kcal/day")
expect Str.contains(view(example(init(0))), "Body Metrics Calculator")

## Challenge oracles. Exact answers: 23, 29, 1649, 1245, 2682, 2180.
## A flawless run awards 100 + 200 + 310 + 420 + 530 + 640 = 2200.
guess_cmd : Model, U64 -> Model
guess_cmd = |model, n| update(model, 1, "guess ${n.to_str()}")

win_run : Model -> Model
win_run = |model| guess_cmd(guess_cmd(guess_cmd(guess_cmd(guess_cmd(guess_cmd(model, 23), 29), 1649), 1245), 2682), 2180)

wrong_run : Model -> Model
wrong_run = |model| guess_cmd(guess_cmd(guess_cmd(guess_cmd(guess_cmd(guess_cmd(guess_cmd(guess_cmd(guess_cmd(model, 1), 1), 1), 1), 1), 1), 1), 1), 1)

started = update(init(0), 1, "play")

expect update(init(0), 1, "play").game_level == 1 and update(init(0), 1, "play").game_status == 1 and update(init(0), 1, "play").game_lives == 3 and update(init(0), 1, "play").game_tries == 3
expect win_run(update(init(0), 1, "play")).game_status == 2 and win_run(update(init(0), 1, "play")).game_score == 2200
expect guess_cmd(update(init(0), 1, "play"), 10).game_tries == 2 and !guess_cmd(update(init(0), 1, "play"), 10).ok and Str.contains(guess_cmd(update(init(0), 1, "play"), 10).message, "higher")
expect Str.contains(guess_cmd(update(init(0), 1, "play"), 40).message, "lower")
expect guess_cmd(update(update(init(0), 1, "play"), 1, "hint"), 23).game_score == 85
expect !update(guess_cmd(update(init(0), 1, "play"), 10), 1, "undo").ok and update(guess_cmd(update(init(0), 1, "play"), 10), 1, "undo").game_tries == 2 and update(guess_cmd(update(init(0), 1, "play"), 10), 1, "undo").game_status == 1
expect !update(update(init(0), 1, "play"), 1, "bmi 70 175").ok and Str.contains(update(update(init(0), 1, "play"), 1, "bmi 70 175").message, "paused")
expect !update(update(init(0), 1, "play"), 1, "example").ok
expect update(update(update(update(init(0), 1, "play"), 1, "quit"), 1, "quit"), 1, "bmi 70 175").ok and lines(update(update(update(update(init(0), 1, "play"), 1, "quit"), 1, "quit"), 1, "bmi 70 175")) == ["BMI: 22.9", "Category: healthy range (18.5 to 24.9)", "Population estimate only - not medical advice."]
expect update(win_run(update(init(0), 1, "play")), 1, "next").game_level == 1 and update(win_run(update(init(0), 1, "play")), 1, "next").game_score == 0 and update(win_run(update(init(0), 1, "play")), 1, "next").game_status == 1
expect wrong_run(update(init(0), 1, "play")).game_status == 3 and wrong_run(update(init(0), 1, "play")).game_lives == 0
expect restore(snapshot(update(init(0), 1, "play"))) == update(init(0), 1, "play")
expect restore("bmi 70 175") == update(init(0), 1, "bmi 70 175")
expect Str.contains(view(init(0)), "Buttons: [play] [guess] [hint] [undo] [score] [next] [quit] [reset] [example] [help]") and Str.contains(stdio_view(init(0)), "Buttons: [play] [guess] [hint] [undo] [score] [next] [quit] [reset] [example] [help]") and Str.contains(view(init(0)), "GOAL: clear all 6 rounds") and Str.contains(view(started), "GOAL: clear all 6 rounds")
expect !update(init(0), 1, "guess 23").ok
expect update(update(init(0), 1, "play"), 1, "23").game_level == 2
expect update(update(init(0), 1, "play"), 1, "guess abc").game_tries == 3 and !update(update(init(0), 1, "play"), 1, "guess abc").ok
expect !update(update(update(update(init(0), 1, "play"), 1, "hint"), 1, "hint"), 1, "hint").ok
expect !update(update(init(0), 1, "play"), 1, "play").ok
expect Str.contains(update(update(init(0), 1, "play"), 1, "score").message, "Round 1/6")

## Second-pass regressions: no hint/tries refund or probing via
## undo, no resurrection after a revealed answer, two-step quit,
## hidden prior result, case-insensitive buttons/aliases, danger
## escalation, implausible-input and tampered-snapshot guards.
expect !update(update(started, 1, "hint"), 1, "undo").ok and update(update(started, 1, "hint"), 1, "undo").game_hints == 1 and guess_cmd(update(update(started, 1, "hint"), 1, "undo"), 23).game_score == 85
expect guess_cmd(update(guess_cmd(started, 10), 1, "undo"), 10).game_tries == 1
expect update(guess_cmd(started, 23), 1, "undo").game_level == 1 and update(guess_cmd(started, 23), 1, "undo").game_score == 0 and guess_cmd(update(guess_cmd(started, 23), 1, "undo"), 23).game_score == 100
expect !update(wrong_run(started), 1, "undo").ok and update(wrong_run(started), 1, "undo").game_status == 3 and update(wrong_run(started), 1, "next").game_level == 1 and update(wrong_run(started), 1, "next").game_status == 1
expect !update(win_run(started), 1, "undo").ok and update(win_run(started), 1, "undo").game_status == 2
expect update(started, 1, "quit").game_status == 1 and Str.contains(update(started, 1, "quit").message, "Quit?") and guess_cmd(update(started, 1, "quit"), 23).game_level == 2
expect update(update(started, 1, "quit"), 1, "quit").game_status == 0 and !update(update(update(started, 1, "quit"), 1, "quit"), 1, "undo").ok and update(update(update(started, 1, "quit"), 1, "quit"), 1, "undo").game_status == 0
expect !update(started, 1, "skip").ok and update(started, 1, "skip").game_level == 1 and update(started, 1, "skip").game_tries == 3 and Str.contains(update(started, 1, "skip").message, "No skipping")
expect !update(started, 1, "Next").ok and update(started, 1, "Next").game_level == 1
expect !Str.contains(view(update(update(init(0), 1, "bmi 70 175"), 1, "play")), "BMI: 22.9") and Str.contains(view(update(update(update(update(init(0), 1, "bmi 70 175"), 1, "play"), 1, "quit"), 1, "quit")), "BMI: 22.9")
expect update(init(0), 1, "Play").game_status == 1 and lines(update(init(0), 1, "BMI 70 175")) == ["BMI: 22.9", "Category: healthy range (18.5 to 24.9)", "Population estimate only - not medical advice."]
expect lines(update(init(0), 1, "BMR M 70 175 30")) == ["BMR: 1649 kcal/day", "Mifflin-St Jeor estimate - population estimate only, not medical advice."] and snapshot(update(init(0), 1, "TDEE Female 70 175 30 Moderate")) == "tdee f 70 175 30 moderate"
expect update(started, 1, "Guess").ok and update(started, 1, "Guess").game_tries == 3 and Str.contains(update(started, 1, "Status").message, "Round 1/6")
expect !update(started, 1, "hint please").ok and update(started, 1, "hint please").game_hints == 0 and !update(init(0), 1, "23").ok
expect Str.contains(view(guess_cmd(guess_cmd(started, 10), 10)), "DANGER: last try") and Str.contains(update(guess_cmd(guess_cmd(started, 10), 10), 1, "score").message, "DANGER")
expect Str.contains(view(guess_cmd(guess_cmd(guess_cmd(guess_cmd(guess_cmd(guess_cmd(started, 1), 1), 1), 1), 1), 1)), "DANGER: last life")
expect Str.contains(guess_cmd(guess_cmd(guess_cmd(guess_cmd(guess_cmd(started, 23), 29), 1649), 1245), 2682).message, "Final round")
expect !guess_cmd(started, 0).ok and guess_cmd(started, 0).game_tries == 3 and !guess_cmd(started, 10001).ok and guess_cmd(started, 10001).game_tries == 3
expect !update(update(init(0), 1, "bmr m 70 175 30"), 1, "bmr f 0.1 50 120").ok and lines(update(update(init(0), 1, "bmr m 70 175 30"), 1, "bmr f 0.1 50 120")) == ["BMR: 1649 kcal/day", "Mifflin-St Jeor estimate - population estimate only, not medical advice."]
expect !update(init(0), 1, "tdee f 0.1 50 120 sedentary").ok and List.is_empty(update(init(0), 1, "tdee f 0.1 50 120 sedentary").words)
expect restore(snapshot(update(started, 1, "hint"))).game_hints == 1 and Str.contains(restore(snapshot(update(started, 1, "hint"))).message, "Paid hint 1/2") and snapshot(restore(snapshot(update(started, 1, "hint")))) == snapshot(update(started, 1, "hint"))
expect restore(snapshot(win_run(started))) == win_run(started) and restore(snapshot(wrong_run(started))) == wrong_run(started)
expect restore(snapshot(update(update(guess_cmd(update(update(init(0), 1, "bmi 70 175"), 1, "play"), 23), 1, "quit"), 1, "quit"))) == update(update(guess_cmd(update(update(init(0), 1, "bmi 70 175"), 1, "play"), 23), 1, "quit"), 1, "quit")
expect restore(" |game 0 0 3 3 0 0 1 0 0 3 3 0 0 0 0") == init(0)
expect restore("bmi 70 175 |game 1 500 3 3 0 0 1 0 0 3 3 0 0 0 0") == init(0)
expect restore(" |game 1 0 3 3 0 0 2 0 0 3 3 0 0 0 0") == init(0)
expect restore(" |game 2 100 3 3 0 1 1 0 0 3 3 0 0 1 1") == init(0)
expect update(started, 1, "Reset").game_status == 0 and update(update(init(0), 1, "bmi 70 175"), 1, "Reset").words == ["bmi", "70", "175"] and lines(update(update(init(0), 1, "bmi 70 175"), 1, "reset")) == ["BMI: 22.9", "Category: healthy range (18.5 to 24.9)", "Population estimate only - not medical advice."]

## Third-pass regressions: next banks harder, reset keeps setup,
## grade, true case-insensitivity, hint charged at score 0 across
## a lost life, legacy fifteen-number snapshots, tighter forgery
## rejection, and no forfeiting an unbanked win.
expect update(win_run(started), 1, "next").game_banked == 2200 and update(win_run(started), 1, "next").game_tier == 2 and update(win_run(started), 1, "next").game_score == 0 and win_run(update(win_run(started), 1, "next")).game_score == 2749 and update(win_run(update(win_run(started), 1, "next")), 1, "next").game_banked == 4949 and update(win_run(update(win_run(started), 1, "next")), 1, "next").game_tier == 3
expect update(wrong_run(started), 1, "next").game_tier == 1 and update(wrong_run(started), 1, "next").game_banked == 0 and update(wrong_run(started), 1, "next").game_status == 1 and !update(started, 1, "next").ok and !update(init(0), 1, "next").ok
expect guess_cmd(update(win_run(started), 1, "next"), 25).game_tries == 2 and guess_cmd(update(win_run(started), 1, "next"), 24).game_score == 125 and guess_cmd(update(win_run(started), 1, "next"), 24).game_level == 2
expect Str.contains(win_run(started).message, "YOU WIN! Grade S") and Str.contains(wrong_run(started).message, "LOSE. Grade F") and Str.contains(view(win_run(started)), "Grade S")
expect !update(win_run(started), 1, "play").ok and !update(win_run(started), 1, "quit").ok and !update(win_run(started), 1, "reset").ok and update(win_run(started), 1, "next").game_status == 1
expect update(init(0), 1, "pLaY").game_status == 1 and update(started, 1, "GuEsS 23").game_level == 2 and snapshot(update(init(0), 1, "TdEe FeMaLe 70 175 30 MoDeRaTe")) == "tdee f 70 175 30 moderate" and update(started, 1, "GiVe Up").game_status == 1
expect guess_cmd(guess_cmd(guess_cmd(guess_cmd(update(started, 1, "hint"), 1), 1), 1), 23).game_score == 85
expect restore(" |game 1 0 3 3 0 0 1 0 0 3 3 0 0 0 0") == started
expect snapshot(restore(snapshot(update(win_run(started), 1, "next")))) == snapshot(update(win_run(started), 1, "next")) and restore(snapshot(update(win_run(started), 1, "next"))).game_banked == 2200 and restore(snapshot(update(win_run(started), 1, "next"))).game_tier == 2
expect restore(" |game 6 2200 3 1 0 6 0 0 0 3 3 0 0 0 0 0 1") == init(0) and restore(" |game 2 0 3 3 0 1 1 0 0 3 3 0 0 0 0 0 1") == init(0) and restore(" |game 6 100 3 3 0 6 2 0 0 3 3 0 0 0 0 0 1") == init(0)
expect restore(" |game 1 0 3 3 0 0 1 0 0 3 3 0 0 0 0 0 9") == init(0) and restore("bogus 1 2 |game 1 0 3 3 0 0 1 0 0 3 3 0 0 0 0 0 1") == init(0) and restore(" |game 01 0 3 3 0 0 1 0 0 3 3 0 0 0 0 0 1") == init(0)
expect update(update(update(init(0), 1, "bmi 70 175"), 1, "play"), 1, "reset").words == ["bmi", "70", "175"] and update(update(win_run(started), 1, "next"), 1, "reset").game_banked == 2200 and update(update(win_run(started), 1, "next"), 1, "reset").game_tier == 2 and update(update(win_run(started), 1, "next"), 1, "reset").game_status == 0

expect restore(snapshot(win_run(started))).message == win_run(started).message
expect restore(snapshot(win_run(started))).ok == win_run(started).ok
expect restore(snapshot(win_run(started))).words == win_run(started).words
expect restore(snapshot(win_run(started))) == win_run(started)
expect restore(snapshot(wrong_run(started))).message == wrong_run(started).message
expect restore(snapshot(wrong_run(started))).ok == wrong_run(started).ok
expect restore(snapshot(wrong_run(started))) == wrong_run(started)
