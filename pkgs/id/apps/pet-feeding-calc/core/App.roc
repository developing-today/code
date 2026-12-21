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

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 400) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 400 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Use feed for a daily food amount or dose for a weight-based dose. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

Model : { words : List(Str), message : Str, ok : Bool }

title = "Pet Feeding & Dose Calculator"
app_id = "pet-feeding-calc"
help = "Enter feed 10 350 2 for a daily food amount, or dose 10 5 for a weight-based dose. Confirm any dose with your vet."

init : U64 -> Model
init = |_seed| { words: [], message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["feed", "10", "350", "2"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    if arg(words, 0) == "feed" {
        apply_feed(model, words)
    } else if arg(words, 0) == "dose" {
        apply_dose(model, words)
    } else {
        { ..model, ok: Bool.False, message: "Try feed 10 350 2 or dose 10 5." }
    }
}

## Weights are tenths of a kilogram (Portions, one decimal place) and the
## feeding rule is whole percent points of body weight. The energy
## allowance is 10 kcal per kg per percent point, so the fixture 2% rule
## allows 20 kcal/kg: a 10 kg pet is allowed 200 kcal a day. Food grams
## are exact integer arithmetic: grams = allowance * 100 / density,
## rounded once at display.
apply_feed : Model, List(Str) -> Model
apply_feed = |model, words| {
    weight = Portions.amount(arg(words, 1), 1)
    density = Portions.amount(arg(words, 2), 0)
    percent = Portions.amount(arg(words, 3), 0)
    if List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "Enter feed, then weight in kg, food kcal per 100 g and the body-weight percent rule." }
    } else if weight == Portions.invalid or weight < 1 or weight > 2000 {
        { ..model, ok: Bool.False, message: "Enter a pet weight above 0 and at most 200 kg, with up to one decimal place." }
    } else if density == Portions.invalid or density < 1 or density > 1000 {
        { ..model, ok: Bool.False, message: "Enter a food energy density from 1 to 1000 kcal per 100 g." }
    } else if percent == Portions.invalid or percent < 1 or percent > 10 {
        { ..model, ok: Bool.False, message: "Enter a feeding rule from 1 to 10 percent of body weight." }
    } else {
        { words, ok: Bool.True, message: "Daily food amount computed. Confirm any dose with your vet." }
    }
}

## Doses are milligrams per kilogram times kilograms; the product is
## computed in hundredths of a milligram so it stays exact, then shown
## to one decimal place.
apply_dose : Model, List(Str) -> Model
apply_dose = |model, words| {
    weight = Portions.amount(arg(words, 1), 1)
    rate = Portions.amount(arg(words, 2), 1)
    if List.len(words) != 3 {
        { ..model, ok: Bool.False, message: "Enter dose, then weight in kg and the dose rate in mg per kg." }
    } else if weight == Portions.invalid or weight < 1 or weight > 2000 {
        { ..model, ok: Bool.False, message: "Enter a pet weight above 0 and at most 200 kg, with up to one decimal place." }
    } else if rate == Portions.invalid or rate < 1 or rate > 1000 {
        { ..model, ok: Bool.False, message: "Enter a dose rate above 0 and at most 100 mg per kg, with up to one decimal place." }
    } else {
        { words, ok: Bool.True, message: "Dose computed. Confirm any dose with your vet before giving it." }
    }
}

lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else if arg(model.words, 0) == "feed" {
        feed_lines(model.words)
    } else {
        dose_lines(model.words)
    }
}

feed_lines : List(Str) -> List(Str)
feed_lines = |words| {
    weight = Portions.amount(arg(words, 1), 1)
    density = Portions.amount(arg(words, 2), 0)
    percent = Portions.amount(arg(words, 3), 0)
    allowance = weight * percent
    grams = (allowance * 100 + density / 2) / density
    [
        "Daily energy allowance: ${allowance.to_str()} kcal (${decimal1(weight)} kg at ${percent.to_str()} percent of body weight)",
        "Food energy density: ${density.to_str()} kcal per 100 g",
        "Food amount: ${grams.to_str()} g per day",
        "Confirm the amount with your vet if your pet's condition changes.",
    ]
}

dose_lines : List(Str) -> List(Str)
dose_lines = |words| {
    weight = Portions.amount(arg(words, 1), 1)
    rate = Portions.amount(arg(words, 2), 1)
    total_hundredths = weight * rate
    total_tenths = (total_hundredths + 5) / 10
    [
        "Dose rate: ${decimal1(rate)} mg per kg",
        "Pet weight: ${decimal1(weight)} kg",
        "Total dose: ${decimal1(total_tenths)} mg",
        "Confirm any dose with your vet before giving it.",
    ]
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

snapshot : Model -> Str
snapshot = |model| Str.join_with(model.words, " ")

restore : Str -> Model
restore = |text| if Str.starts_with(text, "feed ") or Str.starts_with(text, "dose ") { update(init(0), 1, text) } else { init(0) }

## Oracles: the filed fixture (10 kg, 350 kcal/100 g, 2% rule) allows
## 10 * 2 * 10 = 200 kcal, and 200 * 100 / 350 = 57.14 rounds to 57 g.
## The dose oracles are 10 kg * 5.0 mg/kg = 50.0 mg exactly and
## 4.5 kg * 2.5 mg/kg = 11.25 mg, shown as 11.3 mg.
expect lines(example(init(0))) == ["Daily energy allowance: 200 kcal (10.0 kg at 2 percent of body weight)", "Food energy density: 350 kcal per 100 g", "Food amount: 57 g per day", "Confirm the amount with your vet if your pet's condition changes."]
expect lines(update(init(0), 1, "feed 5 400 3")) == ["Daily energy allowance: 150 kcal (5.0 kg at 3 percent of body weight)", "Food energy density: 400 kcal per 100 g", "Food amount: 38 g per day", "Confirm the amount with your vet if your pet's condition changes."]
expect lines(update(init(0), 1, "dose 10 5")) == ["Dose rate: 5.0 mg per kg", "Pet weight: 10.0 kg", "Total dose: 50.0 mg", "Confirm any dose with your vet before giving it."]
expect lines(update(init(0), 1, "dose 4.5 2.5")) == ["Dose rate: 2.5 mg per kg", "Pet weight: 4.5 kg", "Total dose: 11.3 mg", "Confirm any dose with your vet before giving it."]
expect !update(init(0), 1, "feed 0 350 2").ok
expect !update(init(0), 1, "feed 10 0 2").ok
expect !update(init(0), 1, "feed 10 350 11").ok
expect !update(init(0), 1, "dose 10 0").ok
expect !update(init(0), 1, "dose ten 5").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "dose 10 5"))) == update(init(0), 1, "dose 10 5")
expect Str.contains(records(update(init(0), 1, "feed 10 350 2")), "Food amount: 57 g per day")
expect Str.contains(view(example(init(0))), "Pet Feeding & Dose Calculator")
