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

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, help, { reset: init, example, apply })

## milliohms is the exact value; tol is tolerance in hundredths of a
## percent (500 = 5%); tempco is ppm/K, 0 when the command has none;
## saved is the canonical command that produced the result.
Model : { milliohms : U64, tol : U64, tempco : U64, saved : Str, message : Str, ok : Bool }

title = "Resistor Code"
app_id = "resistor-code"
help = "Decode bands4 brown black red gold, bands5, bands6 (last colour is tempco), an SMD code like smd 473, an EIA-96 code like eia96 01B, or encode 4700 into bands. Colours: black brown red orange yellow green blue violet grey white, plus gold and silver."

init : U64 -> Model
init = |_seed| { milliohms: 0, tol: 0, tempco: 0, saved: "", message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["bands4", "yellow", "violet", "red", "gold"])

digit : Str -> I64
digit = |color| match color {
    "black" => 0
    "brown" => 1
    "red" => 2
    "orange" => 3
    "yellow" => 4
    "green" => 5
    "blue" => 6
    "violet" => 7
    "grey" => 8
    "gray" => 8
    "white" => 9
    _ => -1
}

## Multiplier exponent: digit colours are 0..9, gold is -1, silver is -2,
## and -99 is the invalid sentinel (digit's own -1 would collide with gold).
power : Str -> I64
power = |color| match color {
    "gold" => -1
    "silver" => -2
    _ => {
        d = digit(color)
        if d < 0 { -99 } else { d }
    }
}

## Tolerance in hundredths of a percent; -1 when the colour has none.
tolerance : Str -> I64
tolerance = |color| match color {
    "brown" => 100
    "red" => 200
    "green" => 50
    "blue" => 25
    "violet" => 10
    "grey" => 5
    "gray" => 5
    "gold" => 500
    "silver" => 1000
    "none" => 2000
    _ => -1
}

tempco : Str -> I64
tempco = |color| match color {
    "brown" => 100
    "red" => 50
    "orange" => 15
    "yellow" => 25
    "blue" => 10
    "violet" => 5
    "black" => 250
    _ => -1
}

pow10 : U64 -> U64
pow10 = |n| if n == 0 { 1 } else { 10 * pow10(n - 1) }

## Exact ohms text from milliohms: whole part, then a trimmed fraction.
ohms : U64 -> Str
ohms = |milliohms| {
    whole = milliohms / 1000
    frac = milliohms % 1000
    if frac == 0 {
        whole.to_str()
    } else if frac % 100 == 0 {
        "${whole.to_str()}.${(frac / 100).to_str()}"
    } else if frac % 10 == 0 {
        tail = if frac / 10 < 10 { "0" } else { "" }
        "${whole.to_str()}.${tail}${(frac / 10).to_str()}"
    } else {
        tail = if frac < 10 { "00" } else if frac < 100 { "0" } else { "" }
        "${whole.to_str()}.${tail}${frac.to_str()}"
    }
}

percent : U64 -> Str
percent = |hundredths| {
    whole = hundredths / 100
    frac = hundredths % 100
    if frac == 0 {
        whole.to_str()
    } else if frac % 10 == 0 {
        "${whole.to_str()}.${(frac / 10).to_str()}"
    } else {
        tail = if frac < 10 { "0" } else { "" }
        "${whole.to_str()}.${tail}${frac.to_str()}"
    }
}

lines : Model -> List(Str)
lines = |model| {
    if model.saved == "" {
        []
    } else {
        base = ["Resistance: ${ohms(model.milliohms)} Ω", "Tolerance: ±${percent(model.tol)}%"]
        if model.tempco > 0 { List.append(base, "Tempco: ${model.tempco.to_str()} ppm/K") } else { base }
    }
}

decoded : Model, Str, U64, U64, U64 -> Model
decoded = |_model, saved, milliohms, tol, ppm| {
    next = { milliohms, tol, tempco: ppm, saved, message: "", ok: Bool.True }
    { ..next, message: "Decoded ${saved}." }
}

## Shared band decoding: count is 4, 5 or 6 bands.
bands : Model, List(Str), U64 -> Model
bands = |model, words, count| {
    digits = if count == 4 { 2 } else { 3 }
    if List.len(words) != count + 1 {
        Commands.fail(model, "Enter exactly ${count.to_str()} colours after bands${count.to_str()}.")
    } else {
        d1 = digit(Commands.arg(words, 1))
        d2 = digit(Commands.arg(words, 2))
        d3 = if digits == 3 { digit(Commands.arg(words, 3)) } else { 0 }
        mult = power(Commands.arg(words, digits + 1))
        tol = tolerance(Commands.arg(words, digits + 2))
        ppm = if count == 6 { tempco(Commands.arg(words, 6)) } else { 0 }
        significand = if digits == 3 { d1 * 100 + d2 * 10 + d3 } else { d1 * 10 + d2 }
        if d1 < 0 or d2 < 0 or (digits == 3 and d3 < 0) {
            Commands.fail(model, "The first bands must be digit colours: black to white.")
        } else if mult < -2 or mult > 9 {
            Commands.fail(model, "The multiplier band must be a digit colour, gold or silver.")
        } else if tol < 0 {
            Commands.fail(model, "The tolerance band must be brown, red, green, blue, violet, grey, gold, silver or none.")
        } else if count == 6 and ppm < 0 {
            Commands.fail(model, "The tempco band must be black, brown, red, orange, yellow, blue or violet.")
        } else {
            milliohms = significand.to_u64_wrap() * pow10((mult + 3).to_u64_wrap())
            saved = Str.join_with(words, " ")
            decoded(model, saved, milliohms, tol.to_u64_wrap(), ppm.to_u64_wrap())
        }
    }
}

## Three-digit SMD: two significant digits and a power of ten, in ohms.
smd : Model, List(Str) -> Model
smd = |model, words| {
    code = Commands.arg(words, 1)
    bytes = Str.to_utf8(code)
    if List.len(words) != 2 or List.len(bytes) != 3 or List.any(bytes, |b| b < 48 or b > 57) {
        Commands.fail(model, "Enter a three-digit SMD code like smd 473.")
    } else {
        get = |i| ((List.get(bytes, i) ?? 48) - 48).to_u64()
        value = (get(0) * 10 + get(1)) * pow10(get(2)) * 1000
        decoded(model, "smd ${code}", value, 500, 0)
    }
}

## EIA-96: two digits index the E96 significand table, a letter scales it.
e96 : List(U64)
e96 = [100, 102, 105, 107, 110, 113, 115, 118, 121, 124, 127, 130, 133, 137, 140, 143, 147, 150, 154, 158, 162, 165, 169, 174, 178, 182, 187, 191, 196, 200, 205, 210, 215, 221, 226, 232, 237, 243, 249, 255, 261, 267, 274, 280, 287, 294, 301, 309, 316, 324, 332, 340, 348, 357, 365, 374, 383, 392, 402, 412, 422, 432, 442, 453, 464, 475, 487, 499, 511, 523, 536, 549, 562, 576, 590, 604, 619, 634, 649, 665, 681, 698, 715, 732, 750, 768, 787, 806, 825, 845, 866, 887, 909, 931, 953, 976]

## Letter multiplier as a power-of-ten exponent over milliohms.
eia_power : Str -> I64
eia_power = |letter| match letter {
    "A" => 0
    "B" => 1
    "C" => 2
    "D" => 3
    "E" => 4
    "F" => 5
    "X" => -1
    "Y" => -2
    "Z" => -3
    _ => -99
}

eia96 : Model, List(Str) -> Model
eia96 = |model, words| {
    code = Commands.arg(words, 1)
    bytes = Str.to_utf8(code)
    if List.len(words) != 2 or List.len(bytes) != 3 {
        Commands.fail(model, "Enter an EIA-96 code like eia96 01B: two digits and a letter.")
    } else {
        get = |i| List.get(bytes, i) ?? 0
        letter = Str.from_utf8_lossy(List.sublist(bytes, { start: 2, len: 1 }))
        scale = eia_power(letter)
        if get(0) < 48 or get(0) > 57 or get(1) < 48 or get(1) > 57 {
            Commands.fail(model, "The EIA-96 digits must run from 01 to 96.")
        } else if (get(0) - 48) * 10 + (get(1) - 48) < 1 or (get(0) - 48) * 10 + (get(1) - 48) > 96 {
            Commands.fail(model, "The EIA-96 digits must run from 01 to 96.")
        } else if scale == -99 {
            Commands.fail(model, "The EIA-96 letter must be one of A, B, C, D, E, F, X, Y or Z.")
        } else {
            significand = List.get(e96, ((get(0) - 48) * 10 + (get(1) - 48) - 1).to_u64()) ?? 0
            milliohms = if scale >= 0 {
                significand * pow10((scale + 3).to_u64_wrap())
            } else {
                significand * pow10((3 + scale).to_u64_wrap())
            }
            decoded(model, "eia96 ${code}", milliohms, 100, 0)
        }
    }
}

color_name : U64 -> Str
color_name = |d| match d {
    0 => "black"
    1 => "brown"
    2 => "red"
    3 => "orange"
    4 => "yellow"
    5 => "green"
    6 => "blue"
    7 => "violet"
    8 => "grey"
    _ => "white"
}

mult_name : I64 -> Str
mult_name = |e| match e {
    -2 => "silver"
    -1 => "gold"
    _ => color_name(e.to_u64_wrap())
}

## Parse an exact ohms amount (up to 9 whole digits, 3 decimals) to
## milliohms; 0 means unparseable (a real 0 is rejected by the caller too).
parse_ohms : Str -> U64
parse_ohms = |text| {
    bytes = Str.to_utf8(text)
    parsed = List.fold(bytes, { value: 0, dot: Bool.False, whole: 0, fraction: 0, ok: Bool.True }, |acc, b| {
        if !acc.ok {
            acc
        } else if b == 46 and !acc.dot and acc.whole > 0 {
            { ..acc, dot: Bool.True }
        } else if b < 48 or b > 57 or (acc.dot and acc.fraction >= 3) or (!acc.dot and acc.whole >= 9) {
            { ..acc, ok: Bool.False }
        } else {
            value = acc.value * 10 + (b - 48).to_u64()
            if acc.dot { { ..acc, value, fraction: acc.fraction + 1 } } else { { ..acc, value, whole: acc.whole + 1 } }
        }
    })
    if !parsed.ok or parsed.whole == 0 or (parsed.dot and parsed.fraction == 0) {
        0
    } else {
        parsed.value * pow10(3 - parsed.fraction)
    }
}

## Encode milliohms as four bands when an exact two-digit code exists.
encode : Model, List(Str) -> Model
encode = |model, words| {
    milliohms = parse_ohms(Commands.arg(words, 1))
    if List.len(words) != 2 or milliohms == 0 {
        Commands.fail(model, "Enter a resistance like encode 4700 or encode 4.7, above 0 and below 1000000000 ohms.")
    } else {
        ## Strip trailing zeros: value = sig x 10^exp, sig in milliohms/10^k.
        stripped = strip(milliohms, 0)
        sig = stripped.0
        exp = stripped.1.to_i64_wrap() - 3
        if sig < 10 or sig > 99 or exp < -2 or exp > 9 {
            Commands.fail(model, "${Commands.arg(words, 1)} ohms has no exact four-band code; try two significant digits times a power of ten.")
        } else {
            saved = "bands4 ${color_name(sig / 10)} ${color_name(sig % 10)} ${mult_name(exp)} gold"
            next = { milliohms, tol: 500, tempco: 0, saved, message: "", ok: Bool.True }
            { ..next, message: "Encoded as ${saved}." }
        }
    }
}

strip : U64, U64 -> (U64, U64)
strip = |value, zeros| if value % 10 == 0 and value >= 10 { strip(value / 10, zeros + 1) } else { (value, zeros) }

apply : Model, List(Str) -> Model
apply = |model, words| match Commands.arg(words, 0) {
    "bands4" => bands(model, words, 4)
    "bands5" => bands(model, words, 5)
    "bands6" => bands(model, words, 6)
    "smd" => smd(model, words)
    "eia96" => eia96(model, words)
    "encode" => encode(model, words)
    _ => Commands.fail(model, "Try bands4 yellow violet red gold, smd 473, eia96 01B or encode 4700. Enter help for the colour list.")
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

## Snapshot the canonical command, never a derived band list for encodes:
## for an encode the saved text is the band command it produced.
snapshot_body : Model -> Str
snapshot_body = |model| model.saved

restore_body : Str -> Model
restore_body = |text| if text == "" { init(0) } else { update(init(0), 1, text) }

## Oracles: standard colour codes, EIA-96 table edges and round trips.
expect lines(example(init(0))) == ["Resistance: 4700 Ω", "Tolerance: ±5%"]
expect lines(update(init(0), 1, "bands4 brown black red gold")) == ["Resistance: 1000 Ω", "Tolerance: ±5%"]
expect lines(update(init(0), 1, "bands4 red red silver silver")) == ["Resistance: 0.22 Ω", "Tolerance: ±10%"]
expect lines(update(init(0), 1, "bands5 brown black black brown brown")) == ["Resistance: 1000 Ω", "Tolerance: ±1%"]
expect lines(update(init(0), 1, "bands6 orange orange black black brown red")) == ["Resistance: 330 Ω", "Tolerance: ±1%", "Tempco: 50 ppm/K"]
expect lines(update(init(0), 1, "smd 473")) == ["Resistance: 47000 Ω", "Tolerance: ±5%"]
expect lines(update(init(0), 1, "smd 100")) == ["Resistance: 10 Ω", "Tolerance: ±5%"]
expect lines(update(init(0), 1, "eia96 01A")) == ["Resistance: 100 Ω", "Tolerance: ±1%"]
expect lines(update(init(0), 1, "eia96 96F")) == ["Resistance: 97600000 Ω", "Tolerance: ±1%"]
expect lines(update(init(0), 1, "eia96 68X")) == ["Resistance: 49.9 Ω", "Tolerance: ±1%"]
expect update(init(0), 1, "encode 4700").saved == "bands4 yellow violet red gold"
expect update(init(0), 1, "encode 4.7").saved == "bands4 yellow violet gold gold"
expect update(init(0), 1, "encode 0.22").saved == "bands4 red red silver gold"
expect !update(init(0), 1, "bands4 yellow violet pink gold").ok
expect !update(init(0), 1, "bands4 yellow violet red").ok
expect !update(init(0), 1, "smd 47").ok
expect !update(init(0), 1, "eia96 97A").ok
expect !update(init(0), 1, "eia96 01G").ok
expect !update(init(0), 1, "encode 473").ok
expect !update(init(0), 1, "encode 0").ok
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect Str.contains(view(example(init(0))), "Resistor Code")
