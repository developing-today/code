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

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

Model : { words : List(Str), message : Str, ok : Bool }

init : U64 -> Model
init = |_seed| { words: [], message: help, ok: Bool.True }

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

snapshot_body : Model -> Str
snapshot_body = |model| Str.join_with(model.words, " ")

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
help = "Enter bmi 70 175 for weight in kilograms and height in centimetres, bmr m 70 175 30 for sex, weight, height and age, or tdee m 70 175 30 moderate to add an activity level."

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 400, "Use bmi, bmr or tdee. ${help}", { reset: init, example, apply })

example : Model -> Model
example = |model| apply(model, ["bmi", "70", "175"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    if Commands.arg(words, 0) == "bmi" {
        apply_bmi(model, words)
    } else if Commands.arg(words, 0) == "bmr" {
        apply_bmr(model, words)
    } else if Commands.arg(words, 0) == "tdee" {
        apply_tdee(model, words)
    } else {
        { ..model, ok: Bool.False, message: "Try bmi 70 175, bmr m 70 175 30 or tdee m 70 175 30 moderate." }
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
        { words, ok: Bool.True, message: "BMI computed." }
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
        { words, ok: Bool.True, message: "BMR computed." }
    } else {
        { ..model, ok: Bool.False, message: "Enter bmr, then m or f, weight in kilograms, height in centimetres and age in years." }
    }
}

apply_tdee : Model, List(Str) -> Model
apply_tdee = |model, words| {
    if valid_person(words, 6) and activity_factor(Commands.arg(words, 5)) != 0 {
        { words, ok: Bool.True, message: "TDEE computed." }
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

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "bmi ") or Str.starts_with(text, "bmr ") or Str.starts_with(text, "tdee ") { update(init(0), 1, text) } else { init(0) }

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
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "tdee m 70 175 30 moderate"))) == update(init(0), 1, "tdee m 70 175 30 moderate")
expect Str.contains(records(update(init(0), 1, "bmr m 70 175 30")), "BMR: 1649 kcal/day")
expect Str.contains(view(example(init(0))), "Body Metrics Calculator")
