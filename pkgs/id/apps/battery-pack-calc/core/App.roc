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
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Give the cell voltage, cell capacity in amp-hours, then the series and parallel counts. ${help}", { reset: init, example, apply })

Model : { cell_v : U64, cell_ah : U64, series : U64, parallel : U64, crate : U64, message : Str, ok : Bool }

title = "Battery Pack Calculator"
app_id = "battery-pack-calc"
help = "Enter a pack layout. Try pack 3.7 3.0 4 2"

init : U64 -> Model
init = |_seed| { cell_v: 0, cell_ah: 0, series: 0, parallel: 0, crate: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["pack", "3.7", "3.0", "4", "2"])

## Parse a non-negative decimal with at most `places` fraction digits into
## an integer scaled by 10^places. Returns 0 on malformed input; callers
## reject 0 wherever a positive value is required.
parse_scaled : Str, U64 -> U64
parse_scaled = |text, places| {
    parts = Str.split_on(text, ".")
    match parts {
        [whole] => if is_digits(whole) { (U64.from_str(whole) ?? 0) * pow10(places) } else { 0 }
        [whole, frac] => {
            frac_len = Str.count_utf8_bytes(frac)
            if is_digits(whole) and frac_len <= places and (frac == "" or is_digits(frac)) {
                (U64.from_str(whole) ?? 0) * pow10(places) + (U64.from_str(frac) ?? 0) * pow10(places - frac_len)
            } else {
                0
            }
        }
        _ => 0
    }
}

is_digits : Str -> Bool
is_digits = |text| !Str.is_empty(text) and List.all(Str.to_utf8(text), |b| b >= 48 and b <= 57)

pow10 : U64 -> U64
pow10 = |n| if n == 0 { 1 } else { 10 * pow10(n - 1) }

## Like fmt_scaled but drops the fraction entirely when it is zero:
## 100 at scale 1 is "10", 105 is "10.5".
fmt_trim : U64, U64 -> Str
fmt_trim = |value, places| {
    scale = pow10(places)
    if value % scale == 0 { (value / scale).to_str() } else { fmt_scaled(value, places) }
}

whole_num : Str -> U64
whole_num = |text| U64.from_str(text) ?? 0

apply : Model, List(Str) -> Model
apply = |model, words| {
    cell_v = parse_scaled(arg(words, 1), 2)
    cell_ah = parse_scaled(arg(words, 2), 2)
    series = whole_num(arg(words, 3))
    parallel = whole_num(arg(words, 4))
    crate = if List.len(words) >= 6 { parse_scaled(arg(words, 5), 1) } else { 0 }
    if arg(words, 0) != "pack" or (List.len(words) != 5 and List.len(words) != 6) {
        { ..model, ok: Bool.False, message: "Try pack 3.7 3.0 4 2 for a 4S2P pack of 3.7 V, 3.0 Ah cells." }
    } else if cell_v < 10 or cell_v > 9999 {
        { ..model, ok: Bool.False, message: "Enter a cell voltage from 0.10 to 99.99 volts." }
    } else if cell_ah < 1 or cell_ah > 99999 {
        { ..model, ok: Bool.False, message: "Enter a cell capacity from 0.01 to 999.99 amp-hours." }
    } else if series < 1 or series > 99 or parallel < 1 or parallel > 99 {
        { ..model, ok: Bool.False, message: "Choose series and parallel counts from 1 to 99." }
    } else if List.len(words) == 6 and (crate < 1 or crate > 500) {
        { ..model, ok: Bool.False, message: "Enter a discharge rate from 0.1 to 50.0 C." }
    } else {
        {
            cell_v,
            cell_ah,
            series,
            parallel,
            crate,
            ok: Bool.True,
            message: "${series.to_str()}S${parallel.to_str()}P pack of ${fmt_scaled(cell_v, 2)} V, ${fmt_scaled(cell_ah, 2)} Ah cells.",
        }
    }
}

## Render a scaled integer with trailing fraction zeros trimmed, always
## keeping one fraction digit: 1480 at scale 2 is "14.8", 600 is "6.0".
fmt_scaled : U64, U64 -> Str
fmt_scaled = |value, places| {
    scale = pow10(places)
    whole = value / scale
    frac = value % scale
    trimmed = trim_frac(frac, places)
    "${whole.to_str()}.${trimmed}"
}

trim_frac : U64, U64 -> Str
trim_frac = |frac, places| {
    padded = pad_frac(frac, places)
    drop = count_trailing_zeros(padded)
    keep = if places - drop < 1 { 1 } else { places - drop }
    Str.from_utf8_lossy(List.take_first(Str.to_utf8(padded), keep))
}

pad_frac : U64, U64 -> Str
pad_frac = |frac, places| {
    text = frac.to_str()
    missing = places - Str.count_utf8_bytes(text)
    if missing == 0 { text } else { Str.concat(Str.repeat("0", missing), text) }
}

count_trailing_zeros : Str -> U64
count_trailing_zeros = |text| {
    bytes = Str.to_utf8(text)
    count_tz(bytes, List.len(bytes))
}

count_tz : List(U8), U64 -> U64
count_tz = |bytes, idx| {
    if idx == 0 {
        0
    } else if (List.get(bytes, idx - 1) ?? 0) == 48 {
        1 + count_tz(bytes, idx - 1)
    } else {
        0
    }
}

lines : Model -> List(Str)
lines = |model| {
    if model.series == 0 {
        []
    } else {
        pack_v = model.cell_v * model.series
        pack_ah = model.cell_ah * model.parallel
        energy = model.cell_v * model.cell_ah * model.series * model.parallel
        base = [
            "Cells: ${(model.series * model.parallel).to_str()} (${model.series.to_str()}S${model.parallel.to_str()}P)",
            "Pack voltage: ${fmt_scaled(pack_v, 2)} V",
            "Pack capacity: ${fmt_scaled(pack_ah, 2)} Ah",
            "Pack energy: ${fmt_scaled(energy, 4)} Wh",
        ]
        with_rate = if model.crate > 0 {
            current = pack_ah * model.crate
            List.append(base, "Max continuous current: ${fmt_scaled(current, 3)} A at ${fmt_trim(model.crate, 1)} C")
        } else {
            base
        }
        if model.series > 1 or model.parallel > 1 {
            List.append(with_rate, "Use matched cells from the same batch; the weakest cell limits the whole pack.")
        } else {
            with_rate
        }
    }
}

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

## Snapshot the validated input, never the calculated result.
snapshot_body : Model -> Str
snapshot_body = |model| {
    if model.series == 0 {
        ""
    } else if model.crate > 0 {
        "pack ${fmt_scaled(model.cell_v, 2)} ${fmt_scaled(model.cell_ah, 2)} ${model.series.to_str()} ${model.parallel.to_str()} ${fmt_trim(model.crate, 1)}"
    } else {
        "pack ${fmt_scaled(model.cell_v, 2)} ${fmt_scaled(model.cell_ah, 2)} ${model.series.to_str()} ${model.parallel.to_str()}"
    }
}

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "pack ") { update(init(0), 1, text) } else { init(0) }

## Oracles: the issue's worked example (4S2P of 3.7 V, 3.0 Ah cells is
## 14.8 V, 6.0 Ah, 88.8 Wh by hand calculation), C-rate current, typed
## errors that leave prior state untouched, and round-trip equality.
expect lines(example(init(0))) == [
    "Cells: 8 (4S2P)",
    "Pack voltage: 14.8 V",
    "Pack capacity: 6.0 Ah",
    "Pack energy: 88.8 Wh",
    "Use matched cells from the same batch; the weakest cell limits the whole pack.",
]
expect lines(update(init(0), 1, "pack 3.7 3.0 4 2 10")) == [
    "Cells: 8 (4S2P)",
    "Pack voltage: 14.8 V",
    "Pack capacity: 6.0 Ah",
    "Pack energy: 88.8 Wh",
    "Max continuous current: 60.0 A at 10 C",
    "Use matched cells from the same batch; the weakest cell limits the whole pack.",
]
expect lines(update(init(0), 1, "pack 1.2 2.5 1 1")) == [
    "Cells: 1 (1S1P)",
    "Pack voltage: 1.2 V",
    "Pack capacity: 2.5 Ah",
    "Pack energy: 3.0 Wh",
]
expect !update(init(0), 1, "pack 3.7 3.0 0 2").ok
expect !update(init(0), 1, "pack 3.7 3.0 4").ok
expect !update(init(0), 1, "pack x 3.0 4 2").ok
expect !update(init(0), 1, "pack 3.705 3.0 4 2").ok
expect update(example(init(0)), 1, "pack 3.7 3.0 0 2").cell_v == 370
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "pack 3.7 3.0 4 2 10"))) == update(init(0), 1, "pack 3.7 3.0 4 2 10")
expect Str.contains(records(example(init(0))), "88.8 Wh")
expect Str.contains(view(example(init(0))), "Battery Pack Calculator")
expect Str.contains(stdio_view(example(init(0))), "Pack voltage: 14.8 V")
