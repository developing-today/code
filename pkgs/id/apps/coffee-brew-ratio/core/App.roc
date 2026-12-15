import kit.Commands
import kit.Panel
import shared.Portions

App := {}.{{
    State : Model

    program : {{
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }}
    program = {{ init, update, view, layout, records, wants, snapshot, restore }}

    stdio_program : {{
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }}
    stdio_program = {{
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }}
}}

wants : Model -> Str
wants = |_model| "{{}}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| {{ app_id, title, lines: lines(model), message: model.message, ok: model.ok }}

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {{
    TooLong => {{ ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes. Enter help for an example." }}
    Multiline => {{ ..model, ok: Bool.False, message: Commands.multiline_message }}
    Help => {{ ..model, ok: Bool.True, message: help }}
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}}

pair : U64 -> Str
pair = |n| if n < 10 {{ "0${{n.to_str()}}" }} else {{ n.to_str() }}

hundredths : U64 -> Str
hundredths = |n| {{
    units = n / 100
    "${{units.to_str()}}.${{pair(n % 100)}}"
}}

Model : { coffee : U64, ratio : U64, message : Str, ok : Bool }

title = "Coffee Brew Ratio"
app_id = "coffee-brew-ratio"
help = "Enter coffee in grams and the brew ratio denominator (15 for 1:15). Try brew 30 15"

init : U64 -> Model
init = |_seed| { coffee: 0, ratio: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["brew", "30", "15"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    coffee = Portions.amount(arg(words, 1), 0)
    ratio = Portions.amount(arg(words, 2), 0)
    if arg(words, 0) != "brew" or List.len(words) != 3 {
        { ..model, ok: Bool.False, message: help }
    } else if coffee == 0 or coffee > 9999 {
        { ..model, ok: Bool.False, message: "Enter coffee from 1 to 9999 grams." }
    } else if ratio == 0 or ratio > 30 {
        { ..model, ok: Bool.False, message: "Enter a ratio denominator from 1 to 30 (for example 15 for 1:15)." }
    } else {
        { coffee, ratio, ok: Bool.True, message: "Bloom is twice the coffee weight; the rest splits into three pours, the last taking any remainder gram." }
    }
}

lines : Model -> List(Str)
lines = |m| {
    if m.coffee == 0 or !m.ok {
        []
    } else {
        water = m.coffee * m.ratio
        bloom = if m.coffee * 2 > water { water } else { m.coffee * 2 }
        rest = water - bloom
        pour = rest / 3
        last = rest - 2 * pour
        [
            "Water: ${water.to_str()} g",
            "Bloom: ${bloom.to_str()} g",
            "Pours: ${pour.to_str()} g + ${pour.to_str()} g + ${last.to_str()} g",
        ]
    }
}

snapshot : Model -> Str
snapshot = |m| if m.coffee == 0 { "" } else {
    "brew ${m.coffee.to_str()} ${m.ratio.to_str()}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "brew ") { update(init(0), 1, text) } else { init(0) }

## Oracles: the filed worked example (30 g coffee at 1:15 -> 450 g water,
## a 60 g bloom plus three 130 g pours), plus a remainder-gram schedule.
expect lines(example(init(0))) == ["Water: 450 g", "Bloom: 60 g", "Pours: 130 g + 130 g + 130 g"]
expect lines(restore("brew 10 16")) == ["Water: 160 g", "Bloom: 20 g", "Pours: 46 g + 46 g + 48 g"]
expect lines(restore("brew 1 1")) == ["Water: 1 g", "Bloom: 1 g", "Pours: 0 g + 0 g + 0 g"]
expect !restore("brew 0 15").ok
expect !restore("brew 30 0").ok
expect !restore("brew 30 31").ok
expect !restore("brew 30.5 15").ok
expect !restore("brew 30").ok
expect snapshot(restore("brew 1 2")) == "brew 1 2"
expect snapshot(update(example(init(0)), 1, "brew bad")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "brew bad")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("drive 12:00 1 1 1") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Coffee Brew Ratio")
expect Str.contains(records(example(init(0))), "450 g")
expect Str.contains(stdio_view(example(init(0))), "Bloom: 60 g")
