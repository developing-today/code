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
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Decode a capacitor code with cap, or an inductor code with ind. ${help}", { reset: init, example, apply })

## The decoded base value is picofarads for a capacitor and microhenries
## for an inductor; both are exact integers for a three-digit code.
Model : { is_ind : Bool, code : Str, base : U64, tol : Str, has_value : Bool, message : Str, ok : Bool }

title = "Capacitor and Inductor Code Decoder"
app_id = "capacitor-code"
help = "Enter a three-digit code to decode. Try cap 104K"

init : U64 -> Model
init = |_seed| { is_ind: Bool.False, code: "", base: 0, tol: "", has_value: Bool.False, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["cap", "104K"])

pow10 : U64 -> U64
pow10 = |n| if n == 0 { 1 } else { 10 * pow10(n - 1) }

## Tolerance letters per the EIA code: F/G/J/K/M are percent values,
## Z is the asymmetric +80/-20 percent marking.
tolerance : Str -> Str
tolerance = |letter| match letter {
    "F" => "+/-1%"
    "G" => "+/-2%"
    "J" => "+/-5%"
    "K" => "+/-10%"
    "M" => "+/-20%"
    "Z" => "+80%/-20%"
    _ => ""
}

## Parse exactly three digits plus one optional tolerance letter.
parse_code : Str -> Try({ mantissa : U64, mult : U64, tol : Str }, Str)
parse_code = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len != 3 and len != 4 {
        Err("BAD")
    } else if !List.all(List.take_first(bytes, 3), |b| b >= 48 and b <= 57) {
        Err("BAD")
    } else {
        digits = List.take_first(bytes, 3)
        first = ((List.get(digits, 0) ?? 48) - 48).to_u64()
        second = ((List.get(digits, 1) ?? 48) - 48).to_u64()
        mult = ((List.get(digits, 2) ?? 48) - 48).to_u64()
        tol = if len == 4 {
            letter = Str.from_utf8_lossy([(List.get(bytes, 3) ?? 0)])
            tolerance(letter)
        } else {
            ""
        }
        if len == 4 and tol == "" {
            Err("BAD")
        } else {
            Ok({ mantissa: first * 10 + second, mult, tol })
        }
    }
}

cap_unit : U64 -> Str
cap_unit = |pf| {
    if pf >= 1000000 and pf % 1000000 == 0 {
        "${(pf / 1000000).to_str()} uF"
    } else if pf >= 1000 and pf % 1000 == 0 {
        "${(pf / 1000).to_str()} nF"
    } else {
        "${pf.to_str()} pF"
    }
}

ind_unit : U64 -> Str
ind_unit = |uh| {
    if uh >= 1000 and uh % 1000 == 0 {
        "${(uh / 1000).to_str()} mH"
    } else {
        "${uh.to_str()} uH"
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| match arg(words, 0) {
    "cap" => decode(model, words, Bool.False)
    "ind" => decode(model, words, Bool.True)
    _ => { ..model, ok: Bool.False, message: "Try cap 104K or ind 221." }
}

decode : Model, List(Str), Bool -> Model
decode = |model, words, is_ind| {
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Try cap 104K or ind 221." }
    } else {
        code = arg(words, 1)
        match parse_code(code) {
            Err(_) => { ..model, ok: Bool.False, message: "Enter exactly three digits plus an optional tolerance letter (F, G, J, K, M or Z), e.g. cap 104K." }
            Ok(parsed) => {
                base = parsed.mantissa * pow10(parsed.mult)
                label = if is_ind { "Inductor ${code}" } else { "Capacitor ${code}" }
                value = if is_ind { ind_unit(base) } else { cap_unit(base) }
                { is_ind, code, base, tol: parsed.tol, has_value: Bool.True, ok: Bool.True, message: "${label} is ${value}." }
            }
        }
    }
}

lines : Model -> List(Str)
lines = |model| {
    if !model.has_value {
        []
    } else {
        value_line = if model.is_ind {
            "Inductance: ${ind_unit(model.base)} (${model.base.to_str()} uH)"
        } else {
            "Capacitance: ${cap_unit(model.base)} (${model.base.to_str()} pF)"
        }
        tol_line = if model.tol == "" { "Tolerance: not marked" } else { "Tolerance: ${model.tol}" }
        kind_line = if model.is_ind { "Kind: inductor" } else { "Kind: capacitor" }
        [kind_line, "Code: ${model.code}", value_line, tol_line]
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

snapshot_body : Model -> Str
snapshot_body = |model| {
    if !model.has_value {
        ""
    } else if model.is_ind {
        "ind ${model.code}"
    } else {
        "cap ${model.code}"
    }
}

restore_body : Str -> Model
restore_body = |text| {
    if Str.starts_with(text, "cap ") or Str.starts_with(text, "ind ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

## Oracles: the issue's worked examples - 104 is 10 x 10^4 pF = 100 nF
## with K = +/-10%, and inductor 221 is 22 x 10^1 = 220 uH - plus typed
## errors and the snapshot round-trip.
expect lines(example(init(0))) == [
    "Kind: capacitor",
    "Code: 104K",
    "Capacitance: 100 nF (100000 pF)",
    "Tolerance: +/-10%",
]
expect lines(update(init(0), 1, "ind 221")) == [
    "Kind: inductor",
    "Code: 221",
    "Inductance: 220 uH (220 uH)",
    "Tolerance: not marked",
]
expect lines(update(init(0), 1, "cap 105")) == [
    "Kind: capacitor",
    "Code: 105",
    "Capacitance: 1 uF (1000000 pF)",
    "Tolerance: not marked",
]
expect lines(update(init(0), 1, "ind 100")) == [
    "Kind: inductor",
    "Code: 100",
    "Inductance: 10 uH (10 uH)",
    "Tolerance: not marked",
]
expect lines(update(init(0), 1, "cap 472J")) == [
    "Kind: capacitor",
    "Code: 472J",
    "Capacitance: 4700 pF (4700 pF)",
    "Tolerance: +/-5%",
]
expect !update(init(0), 1, "cap 10").ok
expect !update(init(0), 1, "cap 1044").ok
expect !update(init(0), 1, "cap 10A").ok
expect !update(init(0), 1, "cap abc").ok
expect !update(init(0), 1, "ind 2211").ok
expect update(example(init(0)), 1, "cap 99").base == 100000
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "ind 221"))) == update(init(0), 1, "ind 221")
expect Str.contains(records(example(init(0))), "100 nF")
expect Str.contains(view(example(init(0))), "Capacitor and Inductor Code Decoder")
expect Str.contains(stdio_view(update(init(0), 1, "ind 221")), "Inductance: 220 uH")
