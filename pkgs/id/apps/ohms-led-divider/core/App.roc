import kit.Commands
import kit.Panel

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
    Help => { ..model, ok: Bool.True, message: "Size an LED resistor with led, a divider with divider, or solve Ohm's law with current, voltage or resistance. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

## mode: 1 = led, 2 = divider, 3 = current, 4 = voltage, 5 = resistance.
## Inputs are whole millivolts, milliamps and ohms, so every result here
## is exact integer arithmetic: mV / mA = ohm, mA * ohm = mV,
## mV * mA / 1000 = mW.
Model : { mode : U64, a : U64, b : U64, c : U64, has_value : Bool, message : Str, ok : Bool }

title = "Ohm, LED and Voltage-Divider Calculator"
app_id = "ohms-led-divider"
help = "Enter millivolts, milliamps and ohms. Try led 5000 2000 20"

init : U64 -> Model
init = |_seed| { mode: 0, a: 0, b: 0, c: 0, has_value: Bool.False, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["led", "5000", "2000", "20"])

parse_u64 : Str -> Try(U64, Str)
parse_u64 = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err("BAD")
    } else {
        Ok(List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64()))
    }
}

parse3 : List(Str) -> Try((U64, U64, U64), Str)
parse3 = |words| {
    if List.len(words) != 4 {
        Err("BAD")
    } else {
        match (parse_u64(arg(words, 1)), parse_u64(arg(words, 2)), parse_u64(arg(words, 3))) {
            (Ok(a), Ok(b), Ok(c)) => Ok((a, b, c))
            _ => Err("BAD")
        }
    }
}

parse2 : List(Str) -> Try((U64, U64), Str)
parse2 = |words| {
    if List.len(words) != 3 {
        Err("BAD")
    } else {
        match (parse_u64(arg(words, 1)), parse_u64(arg(words, 2))) {
            (Ok(a), Ok(b)) => Ok((a, b))
            _ => Err("BAD")
        }
    }
}

## A resistor rating with at least twice the dissipated power, rounded
## up to a common rating in milliwatts.
rating : U64 -> U64
rating = |mw| {
    doubled = mw * 2
    if doubled <= 125 {
        125
    } else if doubled <= 250 {
        250
    } else if doubled <= 500 {
        500
    } else if doubled <= 1000 {
        1000
    } else {
        doubled
    }
}

volts_text : U64 -> Str
volts_text = |mv| {
    whole = mv / 1000
    frac = mv % 1000
    if frac == 0 {
        "${whole.to_str()} V"
    } else if frac % 100 == 0 {
        "${whole.to_str()}.${(frac / 100).to_str()} V"
    } else if frac % 10 == 0 {
        tenth = (frac / 10) % 10
        hund = frac / 100
        "${whole.to_str()}.${hund.to_str()}${tenth.to_str()} V"
    } else if frac < 10 {
        "${whole.to_str()}.00${frac.to_str()} V"
    } else if frac < 100 {
        "${whole.to_str()}.0${frac.to_str()} V"
    } else {
        "${whole.to_str()}.${frac.to_str()} V"
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| match arg(words, 0) {
    "led" => match parse3(words) {
        Err(_) => { ..model, ok: Bool.False, message: "Try led 5000 2000 20: supply mV, LED forward mV, current mA." }
        Ok((supply, forward, ma)) => {
            if ma == 0 or forward >= supply {
                { ..model, ok: Bool.False, message: "The supply must exceed the LED forward voltage and the current must be above 0 mA." }
            } else {
                { mode: 1, a: supply, b: forward, c: ma, has_value: Bool.True, ok: Bool.True, message: "LED resistor sized." }
            }
        }
    }
    "divider" => match parse3(words) {
        Err(_) => { ..model, ok: Bool.False, message: "Try divider 9000 10000 10000: input mV, top resistor ohm, bottom resistor ohm." }
        Ok((vin, r1, r2)) => {
            if r1 + r2 == 0 {
                { ..model, ok: Bool.False, message: "At least one divider resistor must be above 0 ohm." }
            } else {
                { mode: 2, a: vin, b: r1, c: r2, has_value: Bool.True, ok: Bool.True, message: "Divider output computed." }
            }
        }
    }
    "current" => match parse2(words) {
        Err(_) => { ..model, ok: Bool.False, message: "Try current 5000 1000: voltage mV and resistance ohm give current mA." }
        Ok((mv, ohm)) => {
            if ohm == 0 {
                { ..model, ok: Bool.False, message: "Resistance must be above 0 ohm." }
            } else {
                { mode: 3, a: mv, b: ohm, c: 0, has_value: Bool.True, ok: Bool.True, message: "Current computed." }
            }
        }
    }
    "voltage" => match parse2(words) {
        Err(_) => { ..model, ok: Bool.False, message: "Try voltage 20 150: current mA and resistance ohm give voltage mV." }
        Ok((ma, ohm)) => { mode: 4, a: ma, b: ohm, c: 0, has_value: Bool.True, ok: Bool.True, message: "Voltage computed." }
    }
    "resistance" => match parse2(words) {
        Err(_) => { ..model, ok: Bool.False, message: "Try resistance 5000 20: voltage mV and current mA give resistance ohm." }
        Ok((mv, ma)) => {
            if ma == 0 {
                { ..model, ok: Bool.False, message: "Current must be above 0 mA." }
            } else {
                { mode: 5, a: mv, b: ma, c: 0, has_value: Bool.True, ok: Bool.True, message: "Resistance computed." }
            }
        }
    }
    _ => { ..model, ok: Bool.False, message: "Try led 5000 2000 20, divider 9000 10000 10000, current 5000 1000, voltage 20 150 or resistance 5000 20." }
}

lines : Model -> List(Str)
lines = |model| {
    if !model.has_value {
        []
    } else if model.mode == 1 {
        drop = model.a - model.b
        resistor = drop / model.c
        power = (drop * model.c) / 1000
        [
            "Supply: ${model.a.to_str()} mV",
            "LED forward: ${model.b.to_str()} mV",
            "Current: ${model.c.to_str()} mA",
            "Resistor: ${resistor.to_str()} ohm",
            "Power: ${power.to_str()} mW",
            "Rating: use at least ${rating(power).to_str()} mW",
        ]
    } else if model.mode == 2 {
        vout = (model.a * model.c) / (model.b + model.c)
        equiv = if model.b + model.c == 0 { 0 } else { (model.b * model.c) / (model.b + model.c) }
        [
            "Input: ${model.a.to_str()} mV",
            "Top: ${model.b.to_str()} ohm",
            "Bottom: ${model.c.to_str()} ohm",
            "Output: ${vout.to_str()} mV (${volts_text(vout)})",
            "Equivalent: ${equiv.to_str()} ohm",
        ]
    } else if model.mode == 3 {
        ["Current: ${(model.a / model.b).to_str()} mA"]
    } else if model.mode == 4 {
        mv = model.a * model.b
        ["Voltage: ${mv.to_str()} mV (${volts_text(mv)})"]
    } else {
        ["Resistance: ${(model.a / model.b).to_str()} ohm"]
    }
}

snapshot : Model -> Str
snapshot = |model| {
    if !model.has_value {
        ""
    } else if model.mode == 1 {
        "led ${model.a.to_str()} ${model.b.to_str()} ${model.c.to_str()}"
    } else if model.mode == 2 {
        "divider ${model.a.to_str()} ${model.b.to_str()} ${model.c.to_str()}"
    } else if model.mode == 3 {
        "current ${model.a.to_str()} ${model.b.to_str()}"
    } else if model.mode == 4 {
        "voltage ${model.a.to_str()} ${model.b.to_str()}"
    } else {
        "resistance ${model.a.to_str()} ${model.b.to_str()}"
    }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "led ") or Str.starts_with(text, "divider ") or Str.starts_with(text, "current ") or Str.starts_with(text, "voltage ") or Str.starts_with(text, "resistance ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

## Oracles: the issue's worked examples, by hand - a 5 V supply and a
## 2.0 V LED at 20 mA drop 3 V across the resistor, so 3000/20 = 150 ohm
## and 3000 mV x 20 mA / 1000 = 60 mW; a 10k/10k divider halves 9 V to
## 4.5 V - plus the Ohm's-law trio and typed errors.
expect lines(example(init(0))) == [
    "Supply: 5000 mV",
    "LED forward: 2000 mV",
    "Current: 20 mA",
    "Resistor: 150 ohm",
    "Power: 60 mW",
    "Rating: use at least 125 mW",
]
expect lines(update(init(0), 1, "divider 9000 10000 10000")) == [
    "Input: 9000 mV",
    "Top: 10000 ohm",
    "Bottom: 10000 ohm",
    "Output: 4500 mV (4.5 V)",
    "Equivalent: 5000 ohm",
]
expect lines(update(init(0), 1, "current 5000 1000")) == ["Current: 5 mA"]
expect lines(update(init(0), 1, "voltage 20 150")) == ["Voltage: 3000 mV (3 V)"]
expect lines(update(init(0), 1, "resistance 5000 20")) == ["Resistance: 250 ohm"]
expect !update(init(0), 1, "led 2000 2000 20").ok
expect !update(init(0), 1, "led 5000 2000 0").ok
expect !update(init(0), 1, "divider 9000 0 0").ok
expect !update(init(0), 1, "current 5000 0").ok
expect !update(init(0), 1, "resistance 5000 0").ok
expect !update(init(0), 1, "led 5000 abc 20").ok
expect update(example(init(0)), 1, "led 1 2 3").a == 5000
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "divider 9000 10000 10000"))) == update(init(0), 1, "divider 9000 10000 10000")
expect Str.contains(records(example(init(0))), "Resistor: 150 ohm")
expect Str.contains(view(example(init(0))), "Ohm, LED and Voltage-Divider Calculator")
expect Str.contains(stdio_view(update(init(0), 1, "divider 9000 10000 10000")), "Output: 4500 mV")
