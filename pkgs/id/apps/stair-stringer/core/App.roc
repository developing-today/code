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
    Help => { ..model, ok: Bool.True, message: "Plan a staircase. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

Model : { words : List(Str), message : Str, ok : Bool }

title = "Stair Stringer Calculator"
app_id = "stair-stringer"
help = "Enter calc 2600 13 250 for a 2600 mm total rise over 13 steps with a 250 mm going."

init : U64 -> Model
init = |_seed| { words: [], message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["calc", "2600", "13", "250"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    if arg(words, 0) != "calc" or List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "Try calc 2600 13 250: total rise in mm, step count, going in mm." }
    } else if num_ok(arg(words, 1), 100, 10000) and num_ok(arg(words, 2), 2, 100) and num_ok(arg(words, 3), 100, 600) and num(arg(words, 1)) % num(arg(words, 2)) == 0 {
        { words, ok: Bool.True, message: "Stair planned." }
    } else {
        { ..model, ok: Bool.False, message: "Use a total rise of 100 to 10000 mm that divides evenly by 2 to 100 steps, and a going of 100 to 600 mm." }
    }
}

## Integer square root by Newton iteration on U64.
isqrt : U64 -> U64
isqrt = |n| isqrt_go(n, n)

isqrt_go : U64, U64 -> U64
isqrt_go = |n, x| {
    if x == 0 {
        0
    } else {
        y = (x + n / x) / 2
        if y >= x { x } else { isqrt_go(n, y) }
    }
}

## The stringer spans the total rise and the total run, where the run
## is the going times one fewer than the step count (the top step is
## the landing). Its length is the hypotenuse, rounded to the nearest
## millimetre. Comfort is the classic 2R + G rule.
lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else {
        total_rise = num(arg(model.words, 1))
        steps = num(arg(model.words, 2))
        going = num(arg(model.words, 3))
        rise = total_rise / steps
        run = going * (steps - 1)
        hyp2 = total_rise * total_rise + run * run
        root = isqrt(hyp2)
        stringer = if (root + 1) * (root + 1) - hyp2 < hyp2 - root * root { root + 1 } else { root }
        comfort = 2 * rise + going
        verdict = if comfort >= 600 and comfort <= 650 {
            "Within the 600 to 650 mm comfort range."
        } else {
            "Outside the 600 to 650 mm comfort range: adjust the going."
        }
        [
            "Per-step rise: ${rise.to_str()} mm",
            "Per-step going: ${going.to_str()} mm",
            "Stringer length: ${stringer.to_str()} mm",
            "Comfort (2R+G): ${comfort.to_str()} mm",
            verdict,
        ]
    }
}

snapshot : Model -> Str
snapshot = |model| Str.join_with(model.words, " ")

restore : Str -> Model
restore = |text| if Str.starts_with(text, "calc ") { update(init(0), 1, text) } else { init(0) }

## Oracles: the filed fixture by hand — 2600 mm over 13 steps is a
## 200 mm rise; the run is 250 * 12 = 3000 mm, so the stringer is
## sqrt(2600^2 + 3000^2) = sqrt(15760000) which rounds to 3970 mm;
## comfort is 2 * 200 + 250 = 650 mm, the top of the comfort range.
expect lines(example(init(0))) == ["Per-step rise: 200 mm", "Per-step going: 250 mm", "Stringer length: 3970 mm", "Comfort (2R+G): 650 mm", "Within the 600 to 650 mm comfort range."]
expect lines(update(init(0), 1, "calc 1000 5 250")) == ["Per-step rise: 200 mm", "Per-step going: 250 mm", "Stringer length: 1414 mm", "Comfort (2R+G): 650 mm", "Within the 600 to 650 mm comfort range."]
expect !update(init(0), 1, "calc 2601 13 250").ok
expect !update(init(0), 1, "calc 2600 1 250").ok
expect !update(init(0), 1, "calc 2600 13 99").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "3970 mm")
expect Str.contains(view(example(init(0))), "Stair Stringer Calculator")
