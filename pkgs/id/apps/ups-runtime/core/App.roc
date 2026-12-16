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
    Help => { ..model, ok: Bool.True, message: "Battery capacity is in watt-hours (volts times amp-hours) and the load in watts. Efficiency and depth of discharge are percentages; they default to 85 and 80. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

## Capacity and percentages in tenths, the load in hundredths of a watt.
Model : { battery : U64, load : U64, efficiency : U64, depth : U64, message : Str, ok : Bool }

title = "UPS Runtime"
app_id = "ups-runtime"
help = "Enter battery watt-hours, load watts, and optionally inverter efficiency and depth of discharge in percent. Try runtime 1000 200 85 80"

init : U64 -> Model
init = |_seed| { battery: 0, load: 0, efficiency: 0, depth: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["runtime", "1000", "200", "85", "80"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    count = List.len(words)
    battery = Portions.amount(arg(words, 1), 1)
    load = Portions.amount(arg(words, 2), 2)
    efficiency = if count >= 4 { Portions.amount(arg(words, 3), 1) } else { 850 }
    depth = if count == 5 { Portions.amount(arg(words, 4), 1) } else { 800 }
    if arg(words, 0) != "runtime" or count < 3 or count > 5 {
        { ..model, ok: Bool.False, message: help }
    } else if battery == Portions.invalid or battery == 0 {
        { ..model, ok: Bool.False, message: "Use a battery capacity from 0.1 to 999999.9 Wh." }
    } else if load == Portions.invalid or load == 0 {
        { ..model, ok: Bool.False, message: "Use a load from 0.01 to 999999.99 W." }
    } else if efficiency == Portions.invalid or efficiency == 0 or efficiency > 1000 {
        { ..model, ok: Bool.False, message: "Choose an inverter efficiency above 0 and up to 100 percent." }
    } else if depth == Portions.invalid or depth == 0 or depth > 1000 {
        { ..model, ok: Bool.False, message: "Choose a depth of discharge above 0 and up to 100 percent." }
    } else {
        {
            battery,
            load,
            efficiency,
            depth,
            ok: Bool.True,
            message: "Assumes a steady load. Heavy loads, cold and battery age cut runtime further.",
        }
    }
}

## The stored energy the load can use, scaled: watt-hours times 10^7.
usable : Model -> U64
usable = |model| model.battery * model.efficiency * model.depth

## Usable energy divided by `load` (thousandths of a watt), times `scale`,
## rounded half up. Watt-hours over watts gives hours.
per_load : Model, U64, U64 -> U64
per_load = |model, load, scale| {
    num = usable(model) * scale * 1000
    den = 100000000 * load
    (2 * num + den) / (2 * den)
}

duration : U64 -> Str
duration = |minutes| {
    hours = minutes / 60
    rest = minutes % 60
    if minutes == 0 {
        "under a minute"
    } else if hours == 0 {
        "${rest.to_str()} min"
    } else if rest == 0 {
        "${hours.to_str()} h"
    } else {
        "${hours.to_str()} h ${rest.to_str()} min"
    }
}

## A scaled number with `places` decimals, dropping trailing zeros.
scaled : U64, U64 -> Str
scaled = |n, places| {
    unit = power(places)
    fraction = n % unit
    if fraction == 0 {
        (n / unit).to_str()
    } else {
        "${(n / unit).to_str()}.${digits(fraction, places)}"
    }
}

power : U64 -> U64
power = |places| match places {
    1 => 10
    2 => 100
    _ => 1000
}

## The fraction's digits, padded with leading zeros to `places`, trailing zeros dropped.
digits : U64, U64 -> Str
digits = |fraction, places| if fraction % 10 == 0 { digits(fraction / 10, places - 1) } else { pad(fraction.to_str(), places) }

pad : Str, U64 -> Str
pad = |text, width| if List.len(Str.to_utf8(text)) >= width { text } else { pad("0${text}", width) }

## Half, the same, one and a half, double and triple the load.
steps : List(U64)
steps = [1, 2, 3, 4, 6]

lines : Model -> List(Str)
lines = |model| {
    if model.load == 0 {
        []
    } else {
        load = model.load * 10
        tenths = per_load(model, load, 10)
        stored = (usable(model) + 500000) / 1000000
        summary = [
            "Runs about ${duration(per_load(model, load, 60))} (${scaled(tenths, 1)} hours)",
            "${scaled(stored, 1)} Wh usable of ${scaled(model.battery, 1)} Wh",
        ]
        rows = List.map(steps, |k| {
            row_load = model.load * 5 * k
            "At ${scaled(row_load, 3)} W: ${duration(per_load(model, row_load, 60))}"
        })
        List.concat(summary, rows)
    }
}

snapshot : Model -> Str
snapshot = |m| if m.load == 0 { "" } else { "runtime ${scaled(m.battery, 1)} ${scaled(m.load, 2)} ${scaled(m.efficiency, 1)} ${scaled(m.depth, 1)}" }

restore : Str -> Model
restore = |text| if Str.starts_with(text, "runtime ") { update(init(0), 1, text) } else { init(0) }

## Oracles worked by hand: 1000 Wh x 0.85 x 0.80 = 680 Wh usable; 680 / 200 W
## = 3.4 h = 3 h 24 min; at 100 W 6.8 h, at 400 W 1.7 h = 1 h 42 min.
expect lines(example(init(0))) == ["Runs about 3 h 24 min (3.4 hours)", "680 Wh usable of 1000 Wh", "At 100 W: 6 h 48 min", "At 200 W: 3 h 24 min", "At 300 W: 2 h 16 min", "At 400 W: 1 h 42 min", "At 600 W: 1 h 8 min"]
expect lines(update(init(0), 1, "runtime 1000 200")) == lines(example(init(0)))
expect lines(update(init(0), 1, "runtime 1000 200 85")) == lines(example(init(0)))
expect List.take_first(lines(update(init(0), 1, "runtime 500 300 90 50")), 2) == ["Runs about 45 min (0.8 hours)", "225 Wh usable of 500 Wh"]
expect List.take_first(lines(update(init(0), 1, "runtime 1200 600 100 100")), 2) == ["Runs about 2 h (2 hours)", "1200 Wh usable of 1200 Wh"]
expect List.get(lines(update(init(0), 1, "runtime 1.2 999999.99 100 100")), 0) == Ok("Runs about under a minute (0 hours)")
expect List.get(lines(update(init(0), 1, "runtime 12.5 7.5 92.5 50")), 1) == Ok("5.8 Wh usable of 12.5 Wh")
expect List.get(lines(update(init(0), 1, "runtime 12.5 7.5 92.5 50")), 2) == Ok("At 3.75 W: 1 h 33 min")
expect List.get(lines(update(init(0), 1, "runtime 100 0.05")), 2) == Ok("At 0.025 W: 2720 h")
expect scaled(5, 2) == "0.05" and scaled(5, 3) == "0.005" and scaled(3750, 3) == "3.75" and scaled(10, 3) == "0.01" and scaled(250, 2) == "2.5" and scaled(375, 2) == "3.75" and scaled(10000, 1) == "1000" and scaled(125, 1) == "12.5"
# Errors keep the previous result and say what to fix.
expect !update(init(0), 1, "runtime 0 200").ok
expect !update(init(0), 1, "runtime 1000 0").ok
expect !update(init(0), 1, "runtime 1000 200 0").ok
expect !update(init(0), 1, "runtime 1000 200 100.1").ok
expect !update(init(0), 1, "runtime 1000 200 85 101").ok
expect !update(init(0), 1, "runtime 1000 200 85 0").ok
expect !update(init(0), 1, "runtime 1000").ok
expect !update(init(0), 1, "runtime 1000 200 85 80 1").ok
expect !update(init(0), 1, "runtime 1,000 200").ok
expect !update(init(0), 1, "runtime -5 200").ok
expect !update(init(0), 1, "battery 1000 200").ok
expect lines(update(example(init(0)), 1, "runtime 1000 0")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
# Snapshots restore the same state and view.
expect snapshot(example(init(0))) == "runtime 1000 200 85 80"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "runtime 12.5 7.5 92.5 50"))) == update(init(0), 1, "runtime 12.5 7.5 92.5 50")
expect restore("") == init(0) and restore("battery 1 2") == init(0) and snapshot(init(0)) == ""
expect view(restore(snapshot(example(init(0))))) == view(example(init(0)))
expect Str.contains(view(example(init(0))), "UPS Runtime") and Str.contains(records(example(init(0))), "Runs about 3 h 24 min (3.4 hours)")
expect Str.contains(stdio_view(example(init(0))), "At 600 W: 1 h 8 min")
