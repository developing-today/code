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
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "The first gear or pulley drives the second. Teeth are whole numbers; pulley diameters and the centre distance are millimetres. ${help}", { reset: init, example, apply })

## `lines` holds the last result and `command` the input that made it.
Model : { lines : List(Str), command : Str, message : Str, ok : Bool }

title = "Gear & Pulley Ratio"
app_id = "gear-pulley-ratio"
help = "Enter the driving and driven gear teeth and the input RPM, like gear 12 36 900. For pulleys, enter the driving and driven diameters in millimetres, the input RPM and optionally the centre distance, like pulley 100 300 1500 500"

init : U64 -> Model
init = |_seed| { lines: [], command: "", message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["gear", "12", "36", "900"])

fail : Model, Str -> Model
fail = |model, message| { ..model, ok: Bool.False, message }

within : U64, U64, U64 -> Bool
within = |value, low, high| value != Portions.invalid and value >= low and value <= high

apply : Model, List(Str) -> Model
apply = |model, words| match arg(words, 0) {
    "gear" => gear(model, words)
    "pulley" => pulley(model, words)
    _ => fail(model, help)
}

gear : Model, List(Str) -> Model
gear = |model, words| {
    driver = Portions.amount(arg(words, 1), 0)
    driven = Portions.amount(arg(words, 2), 0)
    rpm = Portions.amount(arg(words, 3), 2)
    if List.len(words) != 4 {
        fail(model, help)
    } else if !within(driver, 1, 10000) or !within(driven, 1, 10000) {
        fail(model, "Use whole tooth counts from 1 to 10000.")
    } else if !within(rpm, 1, 99999999) {
        fail(model, "Use an input speed from 0.01 to 999999.99 RPM.")
    } else {
        done(words, drive(driver, driven, rpm), "Gears in mesh turn in opposite directions. Torque ignores friction losses.")
    }
}

pulley : Model, List(Str) -> Model
pulley = |model, words| {
    count = List.len(words)
    driver = Portions.amount(arg(words, 1), 1)
    driven = Portions.amount(arg(words, 2), 1)
    rpm = Portions.amount(arg(words, 3), 2)
    centre = if count == 5 { Portions.amount(arg(words, 4), 1) } else { 0 }
    if count < 4 or count > 5 {
        fail(model, help)
    } else if !within(driver, 1, 99999) or !within(driven, 1, 99999) {
        fail(model, "Use pulley diameters from 0.1 to 9999.9 mm.")
    } else if !within(rpm, 1, 99999999) {
        fail(model, "Use an input speed from 0.01 to 999999.99 RPM.")
    } else if count == 5 and !within(centre, 1, 99999) {
        fail(model, "Use a centre distance from 0.1 to 9999.9 mm.")
    } else if count == 5 and 2 * centre <= driver + driven {
        fail(model, "The centre distance must be more than half of the two diameters added together, or the pulleys overlap.")
    } else {
        belt = if count == 5 { ["Belt length about ${scaled(belt_length(driver, driven, centre), 1)} mm"] } else { [] }
        done(words, List.concat(drive(driver, driven, rpm), belt), "Assumes an open belt that does not slip. Torque ignores friction losses.")
    }
}

done : List(Str), List(Str), Str -> Model
done = |words, result, message| { lines: result, command: Str.join_with(words, " "), ok: Bool.True, message }

## Ratio, output speed and torque for a driver turning a driven gear or
## pulley; `rpm` is in hundredths.
drive : U64, U64, U64 -> List(Str)
drive = |driver, driven, rpm| {
    torque = rounded(driven * 100, driver)
    ratio = if driven > driver {
        "Ratio ${fixed(torque)}:1 reduction"
    } else if driven < driver {
        "Ratio 1:${fixed(rounded(driver * 100, driven))} overdrive"
    } else {
        "Ratio 1.00:1, direct drive"
    }
    [
        ratio,
        "Output ${scaled(rounded(rpm * driver, driven), 2)} RPM from ${scaled(rpm, 2)} RPM",
        "Torque about ${fixed(torque)} times the input, before losses",
    ]
}

## Pi to ten digits, times 10^9.
pi_scaled : U64
pi_scaled = 3141592654

## Open belt length 2C + pi (D1 + D2) / 2 + (D2 - D1)^2 / 4C, in tenths of a
## millimetre, rounded half up once from the exact fraction.
belt_length : U64, U64, U64 -> U64
belt_length = |d1, d2, c| {
    n2 = pi_scaled * (d1 + d2)
    den2 = 2000000000
    diff = if d2 > d1 { d2 - d1 } else { d1 - d2 }
    n3 = diff * diff
    den3 = 4 * c
    carry = (2 * (n2 % den2) * den3 + 2 * (n3 % den3) * den2 + den2 * den3) / (2 * den2 * den3)
    2 * c + n2 / den2 + n3 / den3 + carry
}

## `num / den`, rounded half up.
rounded : U64, U64 -> U64
rounded = |num, den| (2 * num + den) / (2 * den)

## Hundredths with exactly two decimals, like 3.00.
fixed : U64 -> Str
fixed = |n| {
    cents = n % 100
    padding = if cents < 10 { "0" } else { "" }
    "${(n / 100).to_str()}.${padding}${cents.to_str()}"
}

## A scaled number with `places` decimals, dropping trailing zeros.
scaled : U64, U64 -> Str
scaled = |n, places| {
    unit = if places == 1 { 10 } else { 100 }
    fraction = n % unit
    if fraction == 0 {
        (n / unit).to_str()
    } else if places == 2 and fraction < 10 {
        "${(n / unit).to_str()}.0${fraction.to_str()}"
    } else if places == 2 and fraction % 10 == 0 {
        "${(n / unit).to_str()}.${(fraction / 10).to_str()}"
    } else {
        "${(n / unit).to_str()}.${fraction.to_str()}"
    }
}

lines : Model -> List(Str)
lines = |model| model.lines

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
snapshot_body = |model| model.command

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "gear ") or Str.starts_with(text, "pulley ") { update(init(0), 1, text) } else { init(0) }

## Hand-checked oracles: 12 teeth driving 36 turn 900 RPM into 900 x 12 / 36
## = 300 RPM at 3x the torque. A 100 mm pulley driving 300 mm on 500 mm
## centres needs 1000 + 100 pi + 200^2 / 2000 = 1648.32 mm of belt.
expect lines(example(init(0))) == ["Ratio 3.00:1 reduction", "Output 300 RPM from 900 RPM", "Torque about 3.00 times the input, before losses"]
expect lines(update(init(0), 1, "gear 36 12 900")) == ["Ratio 1:3.00 overdrive", "Output 2700 RPM from 900 RPM", "Torque about 0.33 times the input, before losses"]
expect lines(update(init(0), 1, "gear 20 20 1750.5")) == ["Ratio 1.00:1, direct drive", "Output 1750.5 RPM from 1750.5 RPM", "Torque about 1.00 times the input, before losses"]
expect lines(update(init(0), 1, "gear 7 22 1000")) == ["Ratio 3.14:1 reduction", "Output 318.18 RPM from 1000 RPM", "Torque about 3.14 times the input, before losses"]
expect lines(update(init(0), 1, "gear 1 10000 0.01")) == ["Ratio 10000.00:1 reduction", "Output 0 RPM from 0.01 RPM", "Torque about 10000.00 times the input, before losses"]
expect List.get(lines(update(init(0), 1, "gear 10000 1 999999.99")), 1) == Ok("Output 9999999900 RPM from 999999.99 RPM")
expect lines(update(init(0), 1, "pulley 100 300 1500 500")) == ["Ratio 3.00:1 reduction", "Output 500 RPM from 1500 RPM", "Torque about 3.00 times the input, before losses", "Belt length about 1648.3 mm"]
expect lines(update(init(0), 1, "pulley 100 300 1500")) == ["Ratio 3.00:1 reduction", "Output 500 RPM from 1500 RPM", "Torque about 3.00 times the input, before losses"]
expect List.get(lines(update(init(0), 1, "pulley 50 50 3000 100.1")), 3) == Ok("Belt length about 357.3 mm")
expect belt_length(1000, 3000, 5000) == 16483 and belt_length(3000, 1000, 5000) == 16483
expect fixed(5) == "0.05" and fixed(1000000) == "10000.00" and scaled(5, 2) == "0.05" and scaled(50, 2) == "0.5" and scaled(16483, 1) == "1648.3"
# Errors keep the previous result and say what to fix.
expect !update(init(0), 1, "gear 0 36 900").ok
expect !update(init(0), 1, "gear 12 10001 900").ok
expect !update(init(0), 1, "gear 12.5 36 900").ok
expect !update(init(0), 1, "gear 12 36 0").ok
expect !update(init(0), 1, "gear 12 36").ok
expect !update(init(0), 1, "gear 12 36 900 1").ok
expect !update(init(0), 1, "pulley 100 300 1500 200").ok
expect !update(init(0), 1, "pulley 100 300 1500 0").ok
expect !update(init(0), 1, "pulley 0 300 1500").ok
expect !update(init(0), 1, "pulley 100 10000 1500").ok
expect !update(init(0), 1, "pulley 100 300 -5").ok
expect !update(init(0), 1, "belt 100 300 1500").ok
expect lines(update(example(init(0)), 1, "gear 12 0 900")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
# Snapshots restore the same state and view.
expect snapshot_body(example(init(0))) == "gear 12 36 900"
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "pulley 100 300 1500 500"))) == update(init(0), 1, "pulley 100 300 1500 500")
expect restore_body("") == init(0) and restore_body("belt 1") == init(0) and snapshot_body(init(0)) == ""
expect view(restore_body("gear 36 12 900")) == view(update(init(0), 1, "gear 36 12 900"))
expect Str.contains(view(example(init(0))), "Gear & Pulley Ratio") and Str.contains(records(example(init(0))), "Ratio 3.00:1 reduction")
