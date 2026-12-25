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

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: List.concat(game_lines(model), List.append(lines(model), button_row)), message: model.message, ok: model.ok }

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
}

button_row = "[Play] [Guess] [Hint] [Undo] [Next] [Quit] [Reset]"

disclaimer = "Population estimate only - not medical advice."

## Legacy snapshots (no challenge ever started) keep the exact old
## format: the space-joined calculator words. A challenge state
## appends " |game " plus fifteen numbers: level, score, lives,
## tries, hints, streak, status, the seven prev_* mirrors, and
## has_prev as 1/0.
snapshot : Model -> Str
snapshot = |model| {
    if model.game_status == 0 and model.game_level == 0 and model.game_score == 0 {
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
help = "Challenge: type play to estimate BMI, BMR and TDEE over 6 rounds without the calculator (it is paused while a round runs). Guess a whole number with guess 23 or just 23; hint costs 15 points (max 2 per round); undo takes back one guess or hint; score shows your standing; quit leaves the challenge; next starts again after a win or loss. Population estimate only - not medical advice. Calculator: enter bmi 70 175 for weight in kilograms and height in centimetres, bmr m 70 175 30 for sex, weight, height and age, or tdee m 70 175 30 moderate to add an activity level."

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 400, "Use bmi, bmr or tdee. ${help}", { reset: init, example, apply })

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

apply : Model, List(Str) -> Model
apply = |model, words| {
    cmd = Commands.arg(words, 0)
    if cmd == "play" or cmd == "start" or cmd == "begin" or cmd == "next" or cmd == "again" {
        play_game(model)
    } else if cmd == "guess" {
        if List.len(words) == 2 {
            guess_game(model, Commands.arg(words, 1))
        } else {
            { ..model, ok: Bool.False, message: "Guess one whole number, like guess 23." }
        }
    } else if cmd == "hint" or cmd == "clue" {
        hint_game(model)
    } else if cmd == "undo" {
        undo_game(model)
    } else if cmd == "quit" {
        quit_game(model)
    } else if cmd == "score" {
        { ..model, ok: Bool.True, message: status_text(model) }
    } else if model.game_status == 1 and (cmd == "bmi" or cmd == "bmr" or cmd == "tdee") {
        { ..model, ok: Bool.False, message: paused_text(model) }
    } else if model.game_status == 1 and List.len(words) == 1 and is_number(cmd) {
        guess_game(model, cmd)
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
        { ..model, words: words, ok: Bool.True, message: "BMI computed." }
    }
}

valid_person : List(Str), U64 -> Bool
valid_person = |words, count| {
    sex = Commands.arg(words, 1)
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

apply_bmr : Model, List(Str) -> Model
apply_bmr = |model, words| {
    if valid_person(words, 5) {
        { ..model, words: words, ok: Bool.True, message: "BMR computed." }
    } else {
        { ..model, ok: Bool.False, message: "Enter bmr, then m or f, weight in kilograms, height in centimetres and age in years." }
    }
}

apply_tdee : Model, List(Str) -> Model
apply_tdee = |model, words| {
    if valid_person(words, 6) and activity_factor(Commands.arg(words, 5)) != 0 {
        { ..model, words: words, ok: Bool.True, message: "TDEE computed." }
    } else {
        { ..model, ok: Bool.False, message: "Enter tdee, then m or f, weight, height, age, and an activity level: sedentary, light, moderate, active or athlete." }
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
    base = kg * 100 + 625 * cm - 500 * age
    if Commands.arg(words, 1) == "m" {
        base + 500
    } else {
        base - 16100
    }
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
    1 => { prompt: "Estimate the BMI of a person weighing 70 kg at 175 cm. Guess a whole number; within 2 counts.", answer: 23, tol: 2, hint1: "BMI = kg / (height in metres)^2, so divide 70 by 1.75 x 1.75." }
    2 => { prompt: "Estimate the BMI of a person weighing 95 kg at 180 cm. Guess a whole number; within 2 counts.", answer: 29, tol: 2, hint1: "BMI = kg / (height in metres)^2, so divide 95 by 1.80 x 1.80." }
    3 => { prompt: "Estimate the BMR (kcal/day) of a 30-year-old man, 70 kg, 175 cm. Guess a whole number; within about 10% counts.", answer: 1649, tol: 165, hint1: "Mifflin-St Jeor for men: 10 x kg + 6.25 x cm - 5 x age + 5." }
    4 => { prompt: "Estimate the BMR (kcal/day) of a 45-year-old woman, 60 kg, 165 cm. Guess a whole number; within about 5% counts.", answer: 1245, tol: 62, hint1: "Mifflin-St Jeor for women: 10 x kg + 6.25 x cm - 5 x age - 161." }
    5 => { prompt: "Estimate the TDEE (kcal/day) of a 40-year-old man, 80 kg, 180 cm, moderate activity (factor 1.55). Guess a whole number; within about 5% counts.", answer: 2682, tol: 134, hint1: "Work out his BMR first (10 x kg + 6.25 x cm - 5 x age + 5), then multiply by 1.55." }
    _ => { prompt: "Estimate the TDEE (kcal/day) of a 25-year-old woman, 55 kg, 160 cm, active (factor 1.725). Guess a whole number; within about 3% counts.", answer: 2180, tol: 65, hint1: "Work out her BMR first (10 x kg + 6.25 x cm - 5 x age - 161), then multiply by 1.725." }
}

prompt_of : U64 -> Str
prompt_of = |level| "Round ${level.to_str()}/6: ${round_info(level).prompt} ${disclaimer}"

win_text : U64 -> Str
win_text = |score| "YOU WIN! Final score: ${score.to_str()}. Type next to play again. ${disclaimer}"

lost_text : U64, U64 -> Str
lost_text = |level, score| "GAME OVER. The answer was ${round_info(level).answer.to_str()}. Final score: ${score.to_str()}. Type next to play again. ${disclaimer}"

quit_text : U64 -> Str
quit_text = |score| "Left the challenge with score ${score.to_str()}. Calculator available again; type play to start again."

## Deterministic message for a game state, used by the score command
## and by restore, so a restored challenge reads the same as a fresh
## one in the same state.
status_text : Model -> Str
status_text = |model| {
    if model.game_status == 1 {
        prompt_of(model.game_level)
    } else if model.game_status == 2 {
        win_text(model.game_score)
    } else if model.game_status == 3 {
        lost_text(model.game_level, model.game_score)
    } else if model.game_level > 0 or model.game_score > 0 {
        quit_text(model.game_score)
    } else {
        "No challenge running. Type play to start the 6-round estimation challenge. Score: 0."
    }
}

game_lines : Model -> List(Str)
game_lines = |model| {
    if model.game_status == 1 {
        [
            "Round ${model.game_level.to_str()}/6  Score: ${model.game_score.to_str()}  Lives: ${model.game_lives.to_str()}  Tries: ${model.game_tries.to_str()}  Streak: ${model.game_streak.to_str()}  Hints: ${model.game_hints.to_str()}/2",
            round_info(model.game_level).prompt,
            "Goal: clear 6 rounds. Guess within tolerance; each hint costs 15 points.",
            disclaimer,
        ]
    } else if model.game_status == 2 {
        ["YOU WIN! Final score: ${model.game_score.to_str()}", "Type next to play again.", disclaimer]
    } else if model.game_status == 3 {
        [
            "GAME OVER. Final score: ${model.game_score.to_str()}",
            "The answer was ${round_info(model.game_level).answer.to_str()}.",
            "Type next to play again.",
            disclaimer,
        ]
    } else if model.game_score > 0 or model.game_level > 0 {
        ["Challenge score: ${model.game_score.to_str()} (type play to start again)"]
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

play_game : Model -> Model
play_game = |model| {
    if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/6 first - guess, hint, undo or quit." }
    } else {
        {
            ..model,
            ok: Bool.True,
            message: prompt_of(1),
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
        }
    }
}

quit_game : Model -> Model
quit_game = |model| {
    if model.game_status == 0 and model.game_level == 0 {
        { ..model, ok: Bool.False, message: "No challenge running. Type play to start." }
    } else {
        { ..model, ok: Bool.True, game_status: 0, message: quit_text(model.game_score) }
    }
}

undo_game : Model -> Model
undo_game = |model| {
    if !model.has_prev {
        { ..model, ok: Bool.False, message: "Nothing to undo." }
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

hint_game : Model -> Model
hint_game = |model| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "No challenge running. Type play first, then hint." }
    } else if model.game_hints >= 2 {
        { ..model, ok: Bool.False, message: "No hints left this round (2/2 used). Guess, undo or quit." }
    } else {
        info = round_info(model.game_level)
        base = save_prev(model)
        text = if model.game_hints == 0 {
            "Hint 1/2 (-15 points): ${info.hint1}"
        } else {
            "Hint 2/2 (-15 points): the answer is between ${(info.answer - 2 * info.tol).to_str()} and ${(info.answer + 2 * info.tol).to_str()}."
        }
        { ..base, ok: Bool.True, game_hints: model.game_hints + 1, message: text }
    }
}

## Award for a correct guess: 100 per round level, plus a streak
## bonus of 10 per streak beyond the first, minus 15 per hint used
## this round, floored at 10. A flawless run awards
## 100 + 200 + 310 + 420 + 530 + 640 = 2200.
award_for : Model -> U64
award_for = |model| {
    streak_bonus = if model.game_streak > 0 { 10 * (model.game_streak - 1) } else { 0 }
    gross = 100 * model.game_level + streak_bonus
    hint_cost = 15 * model.game_hints
    if gross > hint_cost + 10 { gross - hint_cost } else { 10 }
}

guess_game : Model, Str -> Model
guess_game = |model, text| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "No challenge running. Type play first, then guess a whole number." }
    } else {
        match parse_u64(text) {
            Err(_) => { ..model, ok: Bool.False, message: "Guesses are whole numbers only, like guess 23. No try used." }
            Ok(guess) => {
                info = round_info(model.game_level)
                base = save_prev(model)
                diff = if guess >= info.answer { guess - info.answer } else { info.answer - guess }
                if diff <= info.tol {
                    award = award_for(model)
                    new_score = model.game_score + award
                    if model.game_level >= 6 {
                        {
                            ..base,
                            ok: Bool.True,
                            game_score: new_score,
                            game_streak: model.game_streak + 1,
                            game_hints: 0,
                            game_tries: 3,
                            game_status: 2,
                            message: win_text(new_score),
                        }
                    } else {
                        {
                            ..base,
                            ok: Bool.True,
                            game_level: model.game_level + 1,
                            game_score: new_score,
                            game_streak: model.game_streak + 1,
                            game_hints: 0,
                            game_tries: 3,
                            message: "Correct! +${award.to_str()} points. ${prompt_of(model.game_level + 1)}",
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
                            message: "Out of tries - aim ${direction}. You lose a life; lives left: ${lives_left.to_str()}, tries reset to 3.${danger} ${prompt_of(model.game_level)}",
                        }
                    } else {
                        {
                            ..base,
                            ok: Bool.False,
                            game_lives: 0,
                            game_tries: 0,
                            game_streak: 0,
                            game_status: 3,
                            message: lost_text(model.game_level, model.game_score),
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
        valid = List.len(nums) == 15
            and level <= 6
            and score <= 100000
            and lives <= 3
            and tries <= 3
            and hints <= 2
            and streak <= 6
            and status <= 3
            and p_level <= 6
            and p_score <= 100000
            and p_lives <= 3
            and p_tries <= 3
            and p_hints <= 2
            and p_streak <= 6
            and p_status <= 3
            and p_flag <= 1
            and (status == 0 or level >= 1)
        if !valid {
            init(0)
        } else {
            base = restore_tool(Commands.arg(parts, 0))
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
                ok: status != 3,
            }
            { ..restored, message: status_text(restored) }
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

expect update(init(0), 1, "play").game_level == 1 and update(init(0), 1, "play").game_status == 1 and update(init(0), 1, "play").game_lives == 3 and update(init(0), 1, "play").game_tries == 3
expect win_run(update(init(0), 1, "play")).game_status == 2 and win_run(update(init(0), 1, "play")).game_score == 2200
expect guess_cmd(update(init(0), 1, "play"), 10).game_tries == 2 and !guess_cmd(update(init(0), 1, "play"), 10).ok and Str.contains(guess_cmd(update(init(0), 1, "play"), 10).message, "higher")
expect Str.contains(guess_cmd(update(init(0), 1, "play"), 40).message, "lower")
expect guess_cmd(update(update(init(0), 1, "play"), 1, "hint"), 23).game_score == 85
expect update(guess_cmd(update(init(0), 1, "play"), 10), 1, "undo").game_tries == 3 and update(guess_cmd(update(init(0), 1, "play"), 10), 1, "undo").game_status == 1
expect !update(update(init(0), 1, "play"), 1, "bmi 70 175").ok and Str.contains(update(update(init(0), 1, "play"), 1, "bmi 70 175").message, "paused")
expect !update(update(init(0), 1, "play"), 1, "example").ok
expect update(update(update(init(0), 1, "play"), 1, "quit"), 1, "bmi 70 175").ok and lines(update(update(update(init(0), 1, "play"), 1, "quit"), 1, "bmi 70 175")) == ["BMI: 22.9", "Category: healthy range (18.5 to 24.9)", "Population estimate only - not medical advice."]
expect update(win_run(update(init(0), 1, "play")), 1, "next").game_level == 1 and update(win_run(update(init(0), 1, "play")), 1, "next").game_score == 0 and update(win_run(update(init(0), 1, "play")), 1, "next").game_status == 1
expect wrong_run(update(init(0), 1, "play")).game_status == 3 and wrong_run(update(init(0), 1, "play")).game_lives == 0
expect restore(snapshot(update(init(0), 1, "play"))) == update(init(0), 1, "play")
expect restore("bmi 70 175") == update(init(0), 1, "bmi 70 175")
expect Str.contains(view(init(0)), "[Play] [Guess] [Hint] [Undo] [Next] [Quit] [Reset]")
expect !update(init(0), 1, "guess 23").ok
expect update(update(init(0), 1, "play"), 1, "23").game_level == 2
expect update(update(init(0), 1, "play"), 1, "guess abc").game_tries == 3 and !update(update(init(0), 1, "play"), 1, "guess abc").ok
expect !update(update(update(update(init(0), 1, "play"), 1, "hint"), 1, "hint"), 1, "hint").ok
expect !update(update(init(0), 1, "play"), 1, "play").ok
expect Str.contains(update(update(init(0), 1, "play"), 1, "score").message, "Round 1/6")
