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
    Help => { ..model, ok: Bool.True, message: "Use needed for a final-exam target or gpa for a GPA. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

Model : { words : List(Str), message : Str, ok : Bool }

title = "Grade & GPA Calculator"
app_id = "grade-gpa-calc"
help = "Enter needed 82 40 90 for a final-exam target, or gpa A 3 B 4 for a GPA."

init : U64 -> Model
init = |_seed| { words: [], message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["needed", "82", "40", "90"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    if arg(words, 0) == "needed" {
        apply_needed(model, words)
    } else if arg(words, 0) == "gpa" {
        apply_gpa(model, words)
    } else {
        { ..model, ok: Bool.False, message: "Try needed 82 40 90 or gpa A 3 B 4." }
    }
}

## Percentages are fixed point tenths of a percent (Portions, one decimal
## place): 82% is 820. The final-exam solve is exact integer arithmetic:
## course = current * (1000 - weight) / 1000 + needed * weight / 1000.
apply_needed : Model, List(Str) -> Model
apply_needed = |model, words| {
    current = Portions.amount(arg(words, 1), 1)
    weight = Portions.amount(arg(words, 2), 1)
    target = Portions.amount(arg(words, 3), 1)
    if List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "Enter needed, then current grade, final weight and target grade." }
    } else if current == Portions.invalid or current > 1000 {
        { ..model, ok: Bool.False, message: "Enter a current grade from 0 to 100 with up to one decimal place." }
    } else if weight == Portions.invalid or weight < 1 or weight > 1000 {
        { ..model, ok: Bool.False, message: "Enter a final-exam weight above 0 and at most 100." }
    } else if target == Portions.invalid or target > 1000 {
        { ..model, ok: Bool.False, message: "Enter a target grade from 0 to 100 with up to one decimal place." }
    } else {
        { words, ok: Bool.True, message: "Final-exam requirement computed." }
    }
}

apply_gpa : Model, List(Str) -> Model
apply_gpa = |model, words| {
    pairs = List.drop_first(words, 1)
    if List.len(pairs) < 2 or List.len(pairs) % 2 != 0 {
        { ..model, ok: Bool.False, message: "Enter gpa followed by grade and credit pairs, like gpa A 3 B 4." }
    } else if valid_pairs(pairs) {
        { words, ok: Bool.True, message: "GPA computed." }
    } else {
        { ..model, ok: Bool.False, message: "Use grades A, B, C, D or F and whole credits from 1 to 30." }
    }
}

valid_pairs : List(Str) -> Bool
valid_pairs = |pairs| match pairs {
    [] => Bool.True
    [grade, credits, .. as rest] => points(grade) != invalid_points and credits_ok(credits) and valid_pairs(rest)
    _ => Bool.False
}

invalid_points : U64
invalid_points = 100

## Grade points in tenths: A = 4.0, B = 3.0, C = 2.0, D = 1.0, F = 0.0.
points : Str -> U64
points = |grade| match grade {
    "A" => 40
    "B" => 30
    "C" => 20
    "D" => 10
    "F" => 0
    _ => invalid_points
}

credits_ok : Str -> Bool
credits_ok = |text| {
    value = Portions.amount(text, 0)
    value != Portions.invalid and value >= 1 and value <= 30
}

lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else if arg(model.words, 0) == "needed" {
        needed_lines(model.words)
    } else {
        gpa_lines(model.words)
    }
}

needed_lines : List(Str) -> List(Str)
needed_lines = |words| {
    current = Portions.amount(arg(words, 1), 1).to_i64()
    weight = Portions.amount(arg(words, 2), 1).to_i64()
    target = Portions.amount(arg(words, 3), 1).to_i64()
    numerator = 1000 * target - current * (1000 - weight)
    if numerator <= 0 {
        ["Needed on final: 0.0%", "The target is already secured without the final."]
    } else {
        needed = (numerator + weight / 2) / weight
        first = "Needed on final: ${decimal1(needed)}%"
        if needed > 1000 {
            [first, "Above 100%: the target is out of reach even with a perfect final."]
        } else {
            [first]
        }
    }
}

gpa_lines : List(Str) -> List(Str)
gpa_lines = |words| {
    totals = List.fold(pairs_of(words), { quality: 0, credits: 0 }, |acc, pair| { quality: acc.quality + pair.points * pair.credits, credits: acc.credits + pair.credits })
    hundredths = (totals.quality * 10 + totals.credits / 2) / totals.credits
    [
        "Credits: ${totals.credits.to_str()}",
        "Quality points: ${decimal1(totals.quality)}",
        "GPA: ${decimal2(hundredths)}",
    ]
}

pairs_of : List(Str) -> List({ points : U64, credits : U64 })
pairs_of = |words| collect_pairs(List.drop_first(words, 1))

collect_pairs : List(Str) -> List({ points : U64, credits : U64 })
collect_pairs = |pairs| match pairs {
    [] => []
    [grade, credits, .. as rest] => List.prepend(collect_pairs(rest), { points: points(grade), credits: Portions.amount(credits, 0) })
    _ => []
}

decimal1 : I64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

decimal2 : U64 -> Str
decimal2 = |hundredths| {
    part = hundredths % 100
    zero = if part < 10 { "0" } else { "" }
    "${(hundredths / 100).to_str()}.${zero}${part.to_str()}"
}

snapshot : Model -> Str
snapshot = |model| Str.join_with(model.words, " ")

restore : Str -> Model
restore = |text| if Str.starts_with(text, "needed ") or Str.starts_with(text, "gpa ") { update(init(0), 1, text) } else { init(0) }

## Oracles: hand-solved final-exam arithmetic (82 * 0.6 + 102 * 0.4 = 90,
## and 82 * 0.6 + 92 * 0.4 = 86) and a hand-computed GPA
## ((4 * 3 + 3 * 4) / 7 = 3.43 to two decimals), plus round-trip equality.
## Note: the filed fixture pairs a 90 target with "about 92"; the exact
## solve for a 90 target is 102.0, and 92.0 is the exact solve for 86.
expect lines(example(init(0))) == ["Needed on final: 102.0%", "Above 100%: the target is out of reach even with a perfect final."]
expect lines(update(init(0), 1, "needed 82 40 86")) == ["Needed on final: 92.0%"]
expect lines(update(init(0), 1, "needed 95 20 90")) == ["Needed on final: 70.0%"]
expect lines(update(init(0), 1, "gpa A 3 B 4")) == ["Credits: 7", "Quality points: 24.0", "GPA: 3.43"]
expect lines(update(init(0), 1, "gpa A 4")) == ["Credits: 4", "Quality points: 16.0", "GPA: 4.00"]
expect !update(init(0), 1, "needed 82 0 90").ok
expect !update(init(0), 1, "needed 82 40 101").ok
expect !update(init(0), 1, "gpa E 3").ok
expect !update(init(0), 1, "gpa A 0").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "gpa A 3 B 4"))) == update(init(0), 1, "gpa A 3 B 4")
expect Str.contains(records(update(init(0), 1, "gpa A 3 B 4")), "GPA: 3.43")
expect Str.contains(view(example(init(0))), "Grade & GPA Calculator")
