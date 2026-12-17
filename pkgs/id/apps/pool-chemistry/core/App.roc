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

num : Str -> U64
num = |text| Portions.amount(text, 0)

num_ok : Str, U64, U64 -> Bool
num_ok = |text, lo, hi| {
    value = num(text)
    value != Portions.invalid and value >= lo and value <= hi
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 300) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 300 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Dose a pool. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

Model : { words : List(Str), message : Str, ok : Bool }

title = "Pool Chemistry Calculator"
app_id = "pool-chemistry"
help = "Enter dose 30000 10 30 for a 30000 litre pool raising free chlorine from 1.0 to 3.0 ppm (tenths)."

init : U64 -> Model
init = |_seed| { words: [], message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["dose", "30000", "10", "30"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    if arg(words, 0) != "dose" or List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "Try dose 30000 10 30: litres, current chlorine in tenths of a ppm, target in tenths." }
    } else if num_ok(arg(words, 1), 100, 1000000) and num_ok(arg(words, 2), 0, 100) and num_ok(arg(words, 3), 0, 100) {
        { words, ok: Bool.True, message: "Dose calculated." }
    } else {
        { ..model, ok: Bool.False, message: "Use 100 to 1000000 litres and chlorine levels of 0.0 to 10.0 ppm, in tenths." }
    }
}

## Pure chlorine needed is volume in litres times the ppm rise in
## milligrams per litre: litres * delta_tenths / 10 gives milligrams.
## Calcium hypochlorite is 65 percent available chlorine, so the dose
## in grams is the pure milligrams times 100 / 65 / 1000, rounded to
## the nearest gram.
lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else {
        litres = num(arg(model.words, 1))
        current = num(arg(model.words, 2))
        target = num(arg(model.words, 3))
        if target <= current {
            [
                "Free chlorine to add: 0.0 ppm",
                "Calcium hypochlorite (65%): 0 g",
                "No dose needed: the current level already meets the target.",
                "Safety: never mix chlorine products; add chemicals to water, never water to chemicals.",
            ]
        } else {
            delta = target - current
            pure_mg = litres * delta / 10
            dose = (pure_mg * 100 / 65 + 500) / 1000
            [
                "Free chlorine to add: ${decimal1(delta)} ppm",
                "Calcium hypochlorite (65%): ${dose.to_str()} g",
                "Dissolve in a bucket of pool water and spread around the deep end with the pump running.",
                "Safety: never mix chlorine products; add chemicals to water, never water to chemicals.",
            ]
        }
    }
}

snapshot : Model -> Str
snapshot = |model| Str.join_with(model.words, " ")

restore : Str -> Model
restore = |text| if Str.starts_with(text, "dose ") { update(init(0), 1, text) } else { init(0) }

## Oracles: the filed fixture by hand — 30000 litres raised by
## 2.0 ppm needs 30000 * 2 = 60000 mg = 60 g of pure chlorine; at
## 65 percent available chlorine that is 60 * 100 / 65 = 92 g of
## calcium hypochlorite, rounded to the nearest gram.
expect lines(example(init(0))) == ["Free chlorine to add: 2.0 ppm", "Calcium hypochlorite (65%): 92 g", "Dissolve in a bucket of pool water and spread around the deep end with the pump running.", "Safety: never mix chlorine products; add chemicals to water, never water to chemicals."]
expect lines(update(init(0), 1, "dose 10000 20 20")) == ["Free chlorine to add: 0.0 ppm", "Calcium hypochlorite (65%): 0 g", "No dose needed: the current level already meets the target.", "Safety: never mix chlorine products; add chemicals to water, never water to chemicals."]
expect !update(init(0), 1, "dose 99 10 30").ok
expect !update(init(0), 1, "dose 30000 10 101").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "92 g")
expect Str.contains(view(example(init(0))), "Pool Chemistry Calculator")
