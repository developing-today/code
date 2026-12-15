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
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

pair : U64 -> Str
pair = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${pair(n % 100)}"
}

Model : { flour : U64, water : U64, starter : U64, starter_hydration : U64, target : U64, message : Str, ok : Bool }

title = "Sourdough Hydration"
app_id = "sourdough-hydration"
help = "Enter flour, water and starter in grams, the starter hydration percent and the target total dough in grams. Try dough 500 350 100 100 1000"

init : U64 -> Model
init = |_seed| { flour: 0, water: 0, starter: 0, starter_hydration: 0, target: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["dough", "500", "350", "100", "100", "1000"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    flour = Portions.amount(arg(words, 1), 0)
    water = Portions.amount(arg(words, 2), 0)
    starter = Portions.amount(arg(words, 3), 0)
    starter_hydration = Portions.amount(arg(words, 4), 0)
    target = Portions.amount(arg(words, 5), 0)
    if arg(words, 0) != "dough" or List.len(words) != 6 {
        { ..model, ok: Bool.False, message: help }
    } else if flour == 0 or flour > 99999 {
        { ..model, ok: Bool.False, message: "Enter flour from 1 to 99999 grams." }
    } else if water > 99999 {
        { ..model, ok: Bool.False, message: "Enter water from 0 to 99999 grams." }
    } else if starter > 99999 {
        { ..model, ok: Bool.False, message: "Enter starter from 0 to 99999 grams." }
    } else if starter_hydration == 0 or starter_hydration > 300 {
        { ..model, ok: Bool.False, message: "Enter the starter hydration as a whole percent from 1 to 300." }
    } else if target == 0 or target > 999999 {
        { ..model, ok: Bool.False, message: "Enter a target total dough from 1 to 999999 grams." }
    } else {
        { flour, water, starter, starter_hydration, target, ok: Bool.True, message: "Total hydration counts the starter in both the flour and water totals, per the filed worked example. Scaled amounts round to the nearest gram." }
    }
}

hydration_tenths : Model -> U64
hydration_tenths = |m| ((m.water + m.starter) * 1000 + (m.flour + m.starter) / 2) / (m.flour + m.starter)

scaled : Model, U64 -> U64
scaled = |m, value| {
    total = m.flour + m.water + m.starter
    (value * m.target * 2 + total) / (2 * total)
}

lines : Model -> List(Str)
lines = |m| {
    if m.flour == 0 or !m.ok {
        []
    } else {
        tenths = hydration_tenths(m)
        whole = tenths / 10
        part = tenths % 10
        flour_g = scaled(m, m.flour)
        water_g = scaled(m, m.water)
        starter_g = scaled(m, m.starter)
        [
            "Total hydration: ${whole.to_str()}.${part.to_str()}%",
            "Scaled flour: ${flour_g.to_str()} g",
            "Scaled water: ${water_g.to_str()} g",
            "Scaled starter: ${starter_g.to_str()} g",
        ]
    }
}

snapshot : Model -> Str
snapshot = |m| if m.flour == 0 { "" } else {
    "dough ${m.flour.to_str()} ${m.water.to_str()} ${m.starter.to_str()} ${m.starter_hydration.to_str()} ${m.target.to_str()}"
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "dough ") { update(init(0), 1, text) } else { init(0) }

## Oracles: the filed worked example (500 g flour, 350 g water, 100 g starter
## at 100% hydration -> 75.0% total hydration; the formula scaled to a 1,000 g
## dough lists 526 g flour, 368 g water, 105 g starter), plus boundary cases.
expect lines(example(init(0))) == ["Total hydration: 75.0%", "Scaled flour: 526 g", "Scaled water: 368 g", "Scaled starter: 105 g"]
expect lines(restore("dough 100 0 0 100 100")) == ["Total hydration: 0.0%", "Scaled flour: 100 g", "Scaled water: 0 g", "Scaled starter: 0 g"]
expect lines(restore("dough 200 150 0 100 350")) == ["Total hydration: 75.0%", "Scaled flour: 200 g", "Scaled water: 150 g", "Scaled starter: 0 g"]
expect !restore("dough 0 350 100 100 1000").ok
expect !restore("dough 500 350 100 0 1000").ok
expect !restore("dough 500 350 100 301 1000").ok
expect !restore("dough 500 350 100 100 0").ok
expect !restore("dough 500 350 100.5 100 1000").ok
expect !restore("dough 500 350").ok
expect snapshot(restore("dough 1 2 3 4 5")) == "dough 1 2 3 4 5"
expect snapshot(update(example(init(0)), 1, "dough bad")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "dough bad")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("drive 12:00 1 1 1") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Sourdough Hydration")
expect Str.contains(records(example(init(0))), "75.0%")
expect Str.contains(stdio_view(example(init(0))), "Scaled flour: 526 g")
