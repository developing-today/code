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
    Help => { ..model, ok: Bool.True, message: "Compare tyre sizes. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

Model : { words : List(Str), message : Str, ok : Bool }

title = "Tyre Size Comparator"
app_id = "tyre-size-compare"
help = "Enter compare 225 65 17 235 60 17 100 to compare 225/65R17 with 235/60R17 at 100 km/h."

init : U64 -> Model
init = |_seed| { words: [], message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["compare", "225", "65", "17", "235", "60", "17", "100"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    if arg(words, 0) != "compare" or List.len(words) != 8 {
        { ..model, ok: Bool.False, message: "Try compare 225 65 17 235 60 17 100: width, aspect and rim for both tyres, then speed in km/h." }
    } else if tyre_ok(words, 1) and tyre_ok(words, 4) and num_ok(arg(words, 7), 1, 300) {
        { words, ok: Bool.True, message: "Tyres compared." }
    } else {
        { ..model, ok: Bool.False, message: "Use widths of 100 to 400 mm, aspects of 20 to 90, rims of 10 to 30 inches and a speed of 1 to 300 km/h." }
    }
}

tyre_ok : List(Str), U64 -> Bool
tyre_ok = |words, base| num_ok(arg(words, base), 100, 400) and num_ok(arg(words, base + 1), 20, 90) and num_ok(arg(words, base + 2), 10, 30)

## Overall diameter in tenths of a millimetre: the rim contributes
## rim_inches * 254 tenths, and each sidewall contributes
## width * aspect / 10 tenths (width in mm times aspect percent).
diameter : List(Str), U64 -> U64
diameter = |words, base| num(arg(words, base + 2)) * 254 + 2 * (num(arg(words, base)) * num(arg(words, base + 1)) / 10)

sidewall : List(Str), U64 -> U64
sidewall = |words, base| num(arg(words, base)) * num(arg(words, base + 1)) / 10

## Circumference in tenths of a millimetre, using pi * 10000 = 31416.
circumference : U64 -> U64
circumference = |dia| dia * 31416 / 10000

signed1 : U64, U64 -> Str
signed1 = |a, b| if a >= b { "+${decimal1(a - b)}" } else { "-${decimal1(b - a)}" }

lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else {
        old_dia = diameter(model.words, 1)
        new_dia = diameter(model.words, 4)
        speed = num(arg(model.words, 7))
        actual_tenths = speed * 10 * new_dia / old_dia
        pct_tenths = if new_dia >= old_dia { (new_dia - old_dia) * 1000 / old_dia } else { (old_dia - new_dia) * 1000 / old_dia }
        pct = if new_dia >= old_dia { "+${decimal1(pct_tenths)}" } else { "-${decimal1(pct_tenths)}" }
        [
            "Current diameter: ${decimal1(old_dia)} mm (sidewall ${decimal1(sidewall(model.words, 1))} mm, circumference ${decimal1(circumference(old_dia))} mm)",
            "New diameter: ${decimal1(new_dia)} mm (sidewall ${decimal1(sidewall(model.words, 4))} mm, circumference ${decimal1(circumference(new_dia))} mm)",
            "Diameter change: ${signed1(new_dia, old_dia)} mm (${pct}%)",
            "At ${speed.to_str()} km/h indicated, actual speed is ${decimal1(actual_tenths)} km/h.",
        ]
    }
}

snapshot : Model -> Str
snapshot = |model| Str.join_with(model.words, " ")

restore : Str -> Model
restore = |text| if Str.starts_with(text, "compare ") { update(init(0), 1, text) } else { init(0) }

## Oracles: by hand — 225/65R17 has a 146.2 mm sidewall (225 * 65 / 100,
## truncated to tenths) and a 431.8 + 292.4 = 724.2 mm diameter;
## 235/60R17 has a 141.0 mm sidewall and a 713.8 mm diameter, 10.4 mm
## smaller, so at 100 km/h indicated the actual speed is
## 100 * 713.8 / 724.2 = 98.5 km/h and the change is -1.4 percent.
expect lines(example(init(0))) == ["Current diameter: 724.2 mm (sidewall 146.2 mm, circumference 2275.1 mm)", "New diameter: 713.8 mm (sidewall 141.0 mm, circumference 2242.4 mm)", "Diameter change: -10.4 mm (-1.4%)", "At 100 km/h indicated, actual speed is 98.5 km/h."]
expect !update(init(0), 1, "compare 225 65 17 235 60 17 0").ok
expect !update(init(0), 1, "compare 99 65 17 235 60 17 100").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "713.8 mm")
expect Str.contains(view(example(init(0))), "Tyre Size Comparator")
