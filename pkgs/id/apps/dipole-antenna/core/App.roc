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
    Help => { ..model, ok: Bool.True, message: "Size an antenna with dipole, quarter or folded followed by frequency in MHz and velocity factor percent. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

## mode: 1 = half-wave dipole, 2 = quarter-wave vertical, 3 = folded dipole.
## Lengths are whole millimetres: the half-wave length in mm is
## 149896229 * vf_percent / (freq_mhz * 100000), from c = 299792458 m/s,
## halved, scaled by the velocity factor, and truncated to whole mm.
Model : { mode : U64, freq : U64, vf : U64, has_value : Bool, message : Str, ok : Bool }

title = "Dipole and Antenna Length Calculator"
app_id = "dipole-antenna"
help = "Enter a frequency and velocity factor. Try dipole 146 95"

init : U64 -> Model
init = |_seed| { mode: 0, freq: 0, vf: 0, has_value: Bool.False, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["dipole", "146", "95"])

parse_u64 : Str -> Try(U64, Str)
parse_u64 = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err("BAD")
    } else {
        Ok(List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64()))
    }
}

half_mm : U64, U64 -> U64
half_mm = |freq, vf| (149896229 * vf) / (freq * 100000)

total_mm : Model -> U64
total_mm = |model| {
    half = half_mm(model.freq, model.vf)
    if model.mode == 2 { half / 2 } else { half }
}

cm_text : U64 -> Str
cm_text = |mm| "${(mm / 10).to_str()}.${(mm % 10).to_str()} cm"

vf_text : U64 -> Str
vf_text = |vf| {
    if vf == 100 {
        "1.00"
    } else if vf < 10 {
        "0.0${vf.to_str()}"
    } else {
        "0.${vf.to_str()}"
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| match arg(words, 0) {
    "dipole" => size(model, words, 1)
    "quarter" => size(model, words, 2)
    "folded" => size(model, words, 3)
    _ => { ..model, ok: Bool.False, message: "Try dipole 146 95, quarter 146 95 or folded 146 95." }
}

size : Model, List(Str), U64 -> Model
size = |model, words, mode| {
    if List.len(words) != 3 {
        { ..model, ok: Bool.False, message: "Enter a frequency in MHz and a velocity factor percent, e.g. dipole 146 95." }
    } else {
        match parse_u64(arg(words, 1)) {
            Err(_) => { ..model, ok: Bool.False, message: "Enter the frequency as whole MHz, e.g. dipole 146 95." }
            Ok(freq) => match parse_u64(arg(words, 2)) {
                Err(_) => { ..model, ok: Bool.False, message: "Enter the velocity factor as a whole percent from 1 to 100, e.g. dipole 146 95." }
                Ok(vf) => {
                    if freq == 0 or vf == 0 or vf > 100 {
                        { ..model, ok: Bool.False, message: "Frequency must be above 0 MHz and the velocity factor a percent from 1 to 100." }
                    } else {
                        next = { mode, freq, vf, has_value: Bool.True, ok: Bool.True, message: "" }
                        total = total_mm(next)
                        { ..next, message: "Total length ${total.to_str()} mm (${cm_text(total)})." }
                    }
                }
            }
        }
    }
}

lines : Model -> List(Str)
lines = |model| {
    if !model.has_value {
        []
    } else {
        total = total_mm(model)
        head = [
            "Frequency: ${model.freq.to_str()} MHz",
            "Velocity factor: ${vf_text(model.vf)}",
        ]
        body = if model.mode == 2 {
            ["Element: ${total.to_str()} mm (${cm_text(total)})"]
        } else if model.mode == 3 {
            [
                "Total: ${total.to_str()} mm (${cm_text(total)})",
                "Per leg: ${(total / 2).to_str()} mm (${cm_text(total / 2)})",
                "Feedpoint: about 300 ohm (four times a plain dipole)",
            ]
        } else {
            [
                "Total: ${total.to_str()} mm (${cm_text(total)})",
                "Per leg: ${(total / 2).to_str()} mm (${cm_text(total / 2)})",
            ]
        }
        List.concat(head, body)
    }
}

snapshot : Model -> Str
snapshot = |model| {
    if !model.has_value {
        ""
    } else if model.mode == 2 {
        "quarter ${model.freq.to_str()} ${model.vf.to_str()}"
    } else if model.mode == 3 {
        "folded ${model.freq.to_str()} ${model.vf.to_str()}"
    } else {
        "dipole ${model.freq.to_str()} ${model.vf.to_str()}"
    }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "dipole ") or Str.starts_with(text, "quarter ") or Str.starts_with(text, "folded ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

## Oracle: the issue's worked example, by hand from c = 299792458 m/s -
## a 146 MHz half wave is 1026.7 mm in free space; at VF 0.95 the wire
## dipole is 975 mm total, 487 mm per leg (whole-mm truncation).
expect lines(example(init(0))) == [
    "Frequency: 146 MHz",
    "Velocity factor: 0.95",
    "Total: 975 mm (97.5 cm)",
    "Per leg: 487 mm (48.7 cm)",
]
expect lines(update(init(0), 1, "quarter 146 95")) == [
    "Frequency: 146 MHz",
    "Velocity factor: 0.95",
    "Element: 487 mm (48.7 cm)",
]
expect lines(update(init(0), 1, "folded 146 95")) == [
    "Frequency: 146 MHz",
    "Velocity factor: 0.95",
    "Total: 975 mm (97.5 cm)",
    "Per leg: 487 mm (48.7 cm)",
    "Feedpoint: about 300 ohm (four times a plain dipole)",
]
expect lines(update(init(0), 1, "dipole 100 100")) == [
    "Frequency: 100 MHz",
    "Velocity factor: 1.00",
    "Total: 1498 mm (149.8 cm)",
    "Per leg: 749 mm (74.9 cm)",
]
expect !update(init(0), 1, "dipole 0 95").ok
expect !update(init(0), 1, "dipole 146 0").ok
expect !update(init(0), 1, "dipole 146 101").ok
expect !update(init(0), 1, "dipole abc 95").ok
expect !update(init(0), 1, "dipole 146").ok
expect update(example(init(0)), 1, "dipole 0 95").freq == 146
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "quarter 146 95"))) == update(init(0), 1, "quarter 146 95")
expect Str.contains(records(example(init(0))), "975 mm")
expect Str.contains(view(example(init(0))), "Dipole and Antenna Length Calculator")
expect Str.contains(stdio_view(update(init(0), 1, "quarter 146 95")), "Element: 487 mm")
