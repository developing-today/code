import kit.Commands
import kit.Panel
import lib.Ui
import lib.RocJson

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


## Area in hundredths of mm²; resistance in nΩ per metre at 20°C; NEC 310.16
## ampacities at 60, 75 and 90°C, with 0 where the table has no entry.
Size : { label : Str, area : U64, copper : U64, aluminium : U64, copper_amps : List(U64), aluminium_amps : List(U64) }

## Thinnest first. Resistance follows the AWG diameter formula and
## 100% IACS copper (58 MS/m); aluminium is 61% IACS.
awg : List(Size)
awg = [
    { label: "18 AWG", area: 82, copper: 20948236, aluminium: 34341370, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "16 AWG", area: 131, copper: 13174475, aluminium: 21597500, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "14 AWG", area: 208, copper: 8285509, aluminium: 13582801, copper_amps: [15, 20, 25], aluminium_amps: [0, 0, 0] },
    { label: "12 AWG", area: 331, copper: 5210808, aluminium: 8542308, copper_amps: [20, 25, 30], aluminium_amps: [15, 20, 25] },
    { label: "10 AWG", area: 526, copper: 3277109, aluminium: 5372310, copper_amps: [30, 35, 40], aluminium_amps: [25, 30, 35] },
    { label: "8 AWG", area: 837, copper: 2060994, aluminium: 3378679, copper_amps: [40, 50, 55], aluminium_amps: [35, 40, 45] },
    { label: "6 AWG", area: 1330, copper: 1296172, aluminium: 2124872, copper_amps: [55, 65, 75], aluminium_amps: [40, 50, 55] },
    { label: "4 AWG", area: 2115, copper: 815171, aluminium: 1336345, copper_amps: [70, 85, 95], aluminium_amps: [55, 65, 75] },
    { label: "3 AWG", area: 2667, copper: 646460, aluminium: 1059770, copper_amps: [85, 100, 115], aluminium_amps: [65, 75, 85] },
    { label: "2 AWG", area: 3363, copper: 512666, aluminium: 840436, copper_amps: [95, 115, 130], aluminium_amps: [75, 90, 100] },
    { label: "1 AWG", area: 4241, copper: 406562, aluminium: 666496, copper_amps: [110, 130, 145], aluminium_amps: [85, 100, 115] },
    { label: "1/0 AWG", area: 5348, copper: 322419, aluminium: 528555, copper_amps: [125, 150, 170], aluminium_amps: [100, 120, 135] },
    { label: "2/0 AWG", area: 6743, copper: 255690, aluminium: 419163, copper_amps: [145, 175, 195], aluminium_amps: [115, 135, 150] },
    { label: "3/0 AWG", area: 8503, copper: 202771, aluminium: 332412, copper_amps: [165, 200, 225], aluminium_amps: [130, 155, 175] },
    { label: "4/0 AWG", area: 10722, copper: 160805, aluminium: 263614, copper_amps: [195, 230, 260], aluminium_amps: [150, 180, 205] },
]

metric : List(Size)
metric = [
    { label: "0.75 mm²", area: 75, copper: 22988506, aluminium: 37686075, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "1 mm²", area: 100, copper: 17241379, aluminium: 28264556, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "1.5 mm²", area: 150, copper: 11494253, aluminium: 18843037, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "2.5 mm²", area: 250, copper: 6896552, aluminium: 11305822, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "4 mm²", area: 400, copper: 4310345, aluminium: 7066139, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "6 mm²", area: 600, copper: 2873563, aluminium: 4710759, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "10 mm²", area: 1000, copper: 1724138, aluminium: 2826456, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "16 mm²", area: 1600, copper: 1077586, aluminium: 1766535, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "25 mm²", area: 2500, copper: 689655, aluminium: 1130582, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "35 mm²", area: 3500, copper: 492611, aluminium: 807559, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "50 mm²", area: 5000, copper: 344828, aluminium: 565291, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "70 mm²", area: 7000, copper: 246305, aluminium: 403779, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "95 mm²", area: 9500, copper: 181488, aluminium: 297522, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "120 mm²", area: 12000, copper: 143678, aluminium: 235538, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
]

## Lengths in mm, current in mA, voltage in mV, limit in tenths of a percent.
Model : { size : [NoSize, Picked(Size)], metal : [Copper, Aluminium], run : U64, current : U64, volts : U64, most : U64, message : Str, ok : Bool, ch_active : Bool, ch_done : Bool, ch_won : Bool, ch_solved : Bool, ch_hinted : Bool, ch_round : U64, ch_score : U64, ch_streak : U64, ch_lives : U64, ch_seed : U64 }

title = "Wire Gauge Ampacity & Voltage-Drop Calculator"
app_id = "awg-wire-drop"
help = "Enter wire <gauge> like wire 12 or wire 4/0 for AWG, or wire 2.5mm2 for metric, then run <metres> (or run 50ft) one way, current <amps> and volts <supply>. Also metal copper|aluminium and max <percent> for the drop to size for. Resistance is at 20°C. Arcade: [Challenge] [Hint] [Next] [Help] — type challenge for a 5-round wire-sizing quiz, answer <gauge> (or guess), hint (-25 points), next to advance or skip."
arcade_idle = "Arcade [Challenge] [Hint] [Next] [Help]: type challenge for a 5-round wire-sizing quiz (Score 0, Goal 400)."

limit : U64
limit = 512

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    chosen = match model.size {
        NoSize => "12 AWG"
        Picked(size) => size.label
    }
    # Put the active choice first for renderers which default to option zero.
    sizes = List.concat(awg, metric)
    others = List.keep_if(sizes, |s| s.label != chosen)
    options = List.prepend(List.map(others, |s| { value: s.label, label: s.label }), { value: chosen, label: chosen })
    metal = metal_name(model.metal)
    other = if model.metal == Copper { "aluminium" } else { "copper" }
    calculator = Ui.form("calculate", [
        Ui.choice_field("Wire size", "wire", options, chosen),
        Ui.choice_field("Metal", "metal", [{ value: metal, label: metal }, { value: other, label: other }], metal),
        Ui.field("text", "One-way run (m or append ft)", "run", if model.run == 0 { "15" } else { thousandths(model.run) }),
        Ui.field("text", "Current (A)", "current", if model.current == 0 { "10" } else { thousandths(model.current) }),
        Ui.field("text", "Supply (V)", "volts", thousandths(model.volts)),
        Ui.field("text", "Maximum drop (%)", "max", tenths_text(model.most)),
        Ui.button("calculate", "Calculate"),
    ])
    results = List.map(lines(model), |line| Ui.text(line))
    rows = if model.ok {
        List.append(results, Ui.text(model.message))
    } else if List.is_empty(results) {
        [Ui.alert("error", model.message)]
    } else {
        List.concat([Ui.alert("error", model.message), Ui.heading(2, "Previous result")], results)
    }
    body = List.prepend(rows, calculator)
    Ui.render_json(Ui.doc(title, Ui.document([Ui.page(title, body)]), [
        Ui.action("example", "example", "Try an example"),
        Ui.action("reset", "reset", "Start over"),
        Ui.action("help", "help", "How to use"),
        Ui.action("challenge", "challenge", "Challenge"),
        Ui.action("hint", "hint", "Hint"),
        Ui.action("next", "next", "Next"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

init : U64 -> Model
init = |_seed| { size: NoSize, metal: Copper, run: 0, current: 0, volts: 12000, most: 30, message: help, ok: Bool.True, ch_active: Bool.False, ch_done: Bool.False, ch_won: Bool.False, ch_solved: Bool.False, ch_hinted: Bool.False, ch_round: 0, ch_score: 0, ch_streak: 0, ch_lives: 0, ch_seed: 0 }

update : Model, U64, Str -> Model
update = |model, _pid, raw| if Str.starts_with(raw, "{") and Str.count_utf8_bytes(raw) <= limit {
    match RocJson.decode(raw) {
        Ok(doc) => calculate(model, doc)
        Err(_) => Commands.fail(model, "Invalid calculation request.")
    }
} else {
    update_line(model, raw)
}

value_of : RocJson, Str -> Str
value_of = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(text) => text
        Err(_) => ""
    }
    Err(_) => ""
}

calculate : Model, RocJson -> Model
calculate = |model, doc| {
    values = match RocJson.get(doc, "values") {
        Ok(fields) => fields
        Err(_) => RocJson.Null
    }
    label = value_of(values, "wire")
    if value_of(doc, "form_id") != "calculate" or value_of(doc, "action_id") != "calculate" or value_of(doc, "kind") != "submit" {
        Commands.fail(model, "Invalid calculation request.")
    } else {
        match List.find_first(List.concat(awg, metric), |s| s.label == label) {
            Err(_) => Commands.fail(model, "Choose a wire size.")
            Ok(size) => {
                # Reuse the command validators. Commit only if all fields pass.
                start = { ..model, size: Picked(size), ok: Bool.True }
                candidate = List.fold(["metal", "run", "current", "volts", "max"], start, |state, key| {
                    if state.ok { apply(state, [key, Str.trim(value_of(values, key))]) } else { state }
                })
                if candidate.ok { candidate } else { Commands.fail(model, candidate.message) }
            }
        }
    }
}

update_line : Model, Str -> Model
update_line = |model, raw| match Commands.read(raw, limit) {
    TooLong => Commands.fail(model, "Use at most 512 bytes. Enter help for an example.")
    Multiline => Commands.fail(model, "Enter one command at a time.")
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => List.fold([["wire", "12"], ["run", "15"], ["current", "10"], ["volts", "12"]], init(0), apply)
    Submit(words) => apply(model, words)
}

apply : Model, List(Str) -> Model
apply = |model, words| match words {
    ["wire", text] => pick(model, text)
    ["wire", text, metal_text] => match metal_of(metal_text) {
        Ok(metal) => {
            proposed = pick({ ..model, metal }, text)
            if proposed.ok { proposed } else { Commands.fail(model, proposed.message) }
        }
        Err(e) => Commands.fail(model, e)
    }
    ["metal", metal_text] => match metal_of(metal_text) {
        Ok(metal) => Commands.succeed({ ..model, metal }, "Using ${metal_name(metal)}.")
        Err(e) => Commands.fail(model, e)
    }
    ["run", text] => match length_of(text) {
        Ok(mm) => Commands.succeed({ ..model, run: mm }, "The run is ${thousandths(mm)} m one way.")
        Err(e) => Commands.fail(model, e)
    }
    ["current", text] => match scaled(strip_unit(text, ["A", "a"]), 3) {
        Ok(ma) if ma >= 1 and ma <= 200000 => Commands.succeed({ ..model, current: ma }, "Current ${thousandths(ma)} A.")
        _ => Commands.fail(model, "Give the current in amps from 0.001 to 200, like current 10.")
    }
    ["volts", text] => match scaled(strip_unit(text, ["V", "v"]), 3) {
        Ok(mv) if mv >= 1000 and mv <= 1000000 => Commands.succeed({ ..model, volts: mv }, "Supply ${thousandths(mv)} V.")
        _ => Commands.fail(model, "Give the supply in volts from 1 to 1000, like volts 12.")
    }
    ["max", text] => match scaled(strip_unit(text, ["%"]), 1) {
        Ok(tenths) if tenths >= 1 and tenths <= 500 => Commands.succeed({ ..model, most: tenths }, "Sizing for a drop of at most ${tenths_text(tenths)}% out and back.")
        _ => Commands.fail(model, "Give max a percentage from 0.1 to 50 with one decimal, like max 3.")
    }
    ["challenge"] => start_challenge(model)
    ["challenge", "restart"] => start_challenge(model)
    ["restart"] => start_challenge(model)
    ["answer", text] => answer_challenge(model, text)
    ["guess", text] => answer_challenge(model, text)
    ["answer", text, "awg"] => answer_challenge(model, text)
    ["guess", text, "awg"] => answer_challenge(model, text)
    ["hint"] => hint_challenge(model)
    ["next"] => next_challenge(model)
    ["skip"] => next_challenge(model)
    _ => Commands.fail(model, help)
}

metal_of : Str -> Try([Copper, Aluminium], Str)
metal_of = |text| match text {
    "copper" => Ok(Copper)
    "cu" => Ok(Copper)
    "aluminium" => Ok(Aluminium)
    "aluminum" => Ok(Aluminium)
    "al" => Ok(Aluminium)
    _ => Err("Choose copper or aluminium.")
}

metal_name : [Copper, Aluminium] -> Str
metal_name = |metal| match metal {
    Copper => "copper"
    Aluminium => "aluminium"
}

pick : Model, Str -> Model
pick = |model, text| match size_of(text) {
    Ok(size) => Commands.succeed({ ..model, size: Picked(size) }, "${size.label} ${metal_name(model.metal)}.")
    Err(_) => Commands.fail(model, "${quoted(text)} is not a size here. Use AWG 18 to 4/0, like 12 or 1/0, or mm² 0.75 to 120, like 2.5mm2.")
}

## 12, 12awg, 4/0, 0000, 2.5mm2 or 2.5mm².
size_of : Str -> Try(Size, [Unknown])
size_of = |text| {
    bare = Str.from_utf8_lossy(List.keep_if(Str.to_utf8(text), |b| b < 128))
    metric_text = if Str.ends_with(bare, "mm2") { Ok(Str.from_utf8_lossy(List.drop_last(Str.to_utf8(bare), 3))) } else if Str.ends_with(bare, "mm") { Ok(Str.from_utf8_lossy(List.drop_last(Str.to_utf8(bare), 2))) } else { Err(None) }
    match metric_text {
        Ok(number) => found(List.find_first(metric, |s| s.label == "${number} mm²"))
        Err(_) => {
            gauge = if Str.ends_with(bare, "awg") { Str.from_utf8_lossy(List.drop_last(Str.to_utf8(bare), 3)) } else { bare }
            named = match gauge {
                "0" => "1/0"
                "00" => "2/0"
                "000" => "3/0"
                "0000" => "4/0"
                _ => gauge
            }
            found(List.find_first(awg, |s| s.label == "${named} AWG"))
        }
    }
}

found : Try(Size, [NotFound]) -> Try(Size, [Unknown])
found = |result| match result {
    Ok(size) => Ok(size)
    Err(_) => Err(Unknown)
}

# --- Parsing ---

strip_unit : Str, List(Str) -> Str
strip_unit = |text, units| match List.find_first(units, |unit| Str.ends_with(text, unit)) {
    Ok(unit) => Str.from_utf8_lossy(List.drop_last(Str.to_utf8(text), Str.count_utf8_bytes(unit)))
    Err(_) => text
}

digits_of : List(U8) -> Try(U64, [Invalid])
digits_of = |bytes| {
    if List.is_empty(bytes) or List.len(bytes) > 9 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(Invalid)
    } else {
        Ok(List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64()))
    }
}

power : U64 -> U64
power = |n| if n == 0 { 1 } else { 10 * power(n - 1) }

scaled : Str, U64 -> Try(U64, [Invalid])
scaled = |text, places| match Str.split_on(text, ".") {
    [whole] => match digits_of(Str.to_utf8(whole)) {
        Ok(n) => Ok(n * power(places))
        Err(e) => Err(e)
    }
    [whole, part] => {
        fraction = Str.to_utf8(part)
        if List.len(fraction) > places or List.is_empty(fraction) {
            Err(Invalid)
        } else {
            match (digits_of(Str.to_utf8(whole)), digits_of(fraction)) {
                (Ok(w), Ok(f)) => Ok(w * power(places) + f * power(places - List.len(fraction)))
                _ => Err(Invalid)
            }
        }
    }
    _ => Err(Invalid)
}

## Metres, or feet with ft, to millimetres; 1 ft is exactly 304.8 mm.
length_of : Str -> Try(U64, Str)
length_of = |text| {
    feet = Str.ends_with(text, "ft")
    number = strip_unit(text, ["ft", "m"])
    problem = "Give the one-way run from 0.1 to 300 m with up to three decimals, like run 15 or run 50ft."
    match scaled(number, 3) {
        Ok(value) => {
            mm = if feet { rounded(value * 3048, 10000) } else { value }
            if mm >= 100 and mm <= 300000 { Ok(mm) } else { Err(problem) }
        }
        Err(_) => Err(problem)
    }
}

quoted : Str -> Str
quoted = |text| "'${text}'"

# --- Formatting ---

rounded : U64, U64 -> U64
rounded = |n, by| (n * 2 + by) // (2 * by)

## Thousandths with trailing zeros dropped: 15000 is 15 and 1500 is 1.5.
thousandths : U64 -> Str
thousandths = |n| {
    part = n % 1000
    whole = (n // 1000).to_str()
    if part == 0 {
        whole
    } else if part % 100 == 0 {
        "${whole}.${(part // 100).to_str()}"
    } else if part % 10 == 0 {
        pad = if part < 100 { "0" } else { "" }
        "${whole}.${pad}${(part // 10).to_str()}"
    } else {
        pad = if part < 10 { "00" } else if part < 100 { "0" } else { "" }
        "${whole}.${pad}${part.to_str()}"
    }
}

## Exactly three decimals.
three : U64 -> Str
three = |n| {
    part = n % 1000
    pad = if part < 10 { "00" } else if part < 100 { "0" } else { "" }
    "${(n // 1000).to_str()}.${pad}${part.to_str()}"
}

## Exactly two decimals.
two : U64 -> Str
two = |n| {
    part = n % 100
    pad = if part < 10 { "0" } else { "" }
    "${(n // 100).to_str()}.${pad}${part.to_str()}"
}

## Exactly one decimal.
tenths_text : U64 -> Str
tenths_text = |n| "${(n // 10).to_str()}.${(n % 10).to_str()}"

# --- Results ---

resistance : Model, Size -> U64
resistance = |model, size| match model.metal {
    Copper => size.copper
    Aluminium => size.aluminium
}

ratings : Model, Size -> List(U64)
ratings = |model, size| match model.metal {
    Copper => size.copper_amps
    Aluminium => size.aluminium_amps
}

## The largest breaker NEC 240.4(D) allows on the smallest conductors.
breaker : Model, Size -> Try(U64, [None])
breaker = |model, size| match (model.metal, size.label) {
    (Copper, "14 AWG") => Ok(15)
    (Copper, "12 AWG") => Ok(20)
    (Copper, "10 AWG") => Ok(30)
    (Aluminium, "12 AWG") => Ok(15)
    (Aluminium, "10 AWG") => Ok(25)
    _ => Err(None)
}

rating_lines : Model, Size -> List(Str)
rating_lines = |model, size| match ratings(model, size) {
    [low, middle, high] if low > 0 => {
        table = "Ampacity (NEC 310.16, 30°C ambient, up to 3 conductors): ${low.to_str()} A at 60°C, ${middle.to_str()} A at 75°C, ${high.to_str()} A at 90°C"
        protect = match breaker(model, size) {
            Ok(amps) => ["Overcurrent protection at most ${amps.to_str()} A (NEC 240.4(D))"]
            Err(_) => []
        }
        amps_text = thousandths(model.current)
        check = if model.current == 0 {
            []
        } else if model.current <= low * 1000 {
            ["${amps_text} A is within the 60°C rating."]
        } else if model.current <= middle * 1000 {
            ["${amps_text} A needs 75°C insulation and terminals."]
        } else if model.current <= high * 1000 {
            ["${amps_text} A needs 90°C insulation; most terminals are rated 75°C, so size up."]
        } else {
            ["${amps_text} A is more than this wire is rated for."]
        }
        List.concat(List.prepend(protect, table), check)
    }
    _ => ["NEC 310.16 gives no ampacity for ${size.label} ${metal_name(model.metal)}."]
}

## Volts × 10¹⁵ dropped by one conductor of the run.
drop_of : Model, Size -> U64
drop_of = |model, size| resistance(model, size) * model.current * model.run

drop_line : Model, Str, U64 -> Str
drop_line = |model, lead, product| "${lead} ${three(rounded(product, 1000000000000))} V (${tenths_text(rounded(product, 1000000000 * model.volts))}% of ${thousandths(model.volts)} V)"

## The thinnest size of the same kind whose drop out and back stays in the limit.
advice : Model, Size -> Str
advice = |model, size| {
    family = if Str.ends_with(size.label, "AWG") { awg } else { metric }
    allowed = model.volts * model.most * 1000000000
    match List.find_first(family, |s| 2 * resistance(model, s) * model.current * model.run <= allowed) {
        Ok(fit) => "For at most ${tenths_text(model.most)}% out and back, use ${fit.label} or thicker."
        Err(_) => "No size here keeps the drop out and back within ${tenths_text(model.most)}%; shorten the run or raise the voltage."
    }
}

lines : Model -> List(Str)
lines = |model| List.concat(calculator_lines(model), challenge_lines(model))

calculator_lines : Model -> List(Str)
calculator_lines = |model| match model.size {
    NoSize => []
    Picked(size) => {
        ohms = resistance(model, size)
        head = "${size.label} ${metal_name(model.metal)}: ${two(size.area)} mm², ${three(rounded(ohms, 1000))} mΩ/m at 20°C"
        product = drop_of(model, size)
        drops = if model.run == 0 or model.current == 0 {
            ["Enter run and current for the voltage drop."]
        } else {
            [
                drop_line(model, "Over ${thousandths(model.run)} m at ${thousandths(model.current)} A, one conductor drops", product),
                drop_line(model, "Out and back (${thousandths(2 * model.run)} m of wire), the circuit drops", 2 * product),
                advice(model, size),
            ]
        }
        List.concat(List.prepend(rating_lines(model, size), head), drops)
    }
}

# --- Arcade challenge ---
# A fixed, seeded 5-round quiz: name the thinnest AWG gauge whose drop out
# and back stays within the limit, using the same test as advice above.
# Correct: 100 + 10 per current streak. Hint: -25, once per round.
# Wrong answer or skipping with next: -1 of 3 lives. Goal: 400 points.

challenge_params : U64 -> { run : U64, current : U64, volts : U64, most : U64, metal : [Copper, Aluminium] }
challenge_params = |round| match round {
    1 => { run: 15000, current: 10000, volts: 12000, most: 30, metal: Copper }
    2 => { run: 30000, current: 20000, volts: 24000, most: 30, metal: Copper }
    3 => { run: 50000, current: 30000, volts: 48000, most: 20, metal: Copper }
    4 => { run: 75000, current: 40000, volts: 120000, most: 20, metal: Aluminium }
    _ => { run: 100000, current: 50000, volts: 230000, most: 10, metal: Copper }
}

challenge_resistance : [Copper, Aluminium], Size -> U64
challenge_resistance = |metal, size| match metal {
    Copper => size.copper
    Aluminium => size.aluminium
}

challenge_answer : U64 -> Size
challenge_answer = |round| {
    params = challenge_params(round)
    allowed = params.volts * params.most * 1000000000
    match List.find_first(awg, |s| 2 * challenge_resistance(params.metal, s) * params.current * params.run <= allowed) {
        Ok(fit) => fit
        Err(_) => { label: "4/0 AWG", area: 10722, copper: 160805, aluminium: 263614, copper_amps: [195, 230, 260], aluminium_amps: [150, 180, 205] }
    }
}

challenge_prompt : U64 -> Str
challenge_prompt = |round| {
    params = challenge_params(round)
    "Level ${round.to_str()}/5: ${metal_name(params.metal)} run ${thousandths(params.run)} m one way, ${thousandths(params.current)} A, ${thousandths(params.volts)} V supply, max ${tenths_text(params.most)}% drop out and back. Answer with the thinnest AWG gauge, like answer 4 or answer 2/0."
}

challenge_status : Model -> Str
challenge_status = |model| {
    danger = if model.ch_active and model.ch_lives == 1 { " DANGER: 1 life left!" } else { "" }
    "Arcade Level ${model.ch_round.to_str()}/5 | Score ${model.ch_score.to_str()}/400 Goal | Streak ${model.ch_streak.to_str()} | Lives ${model.ch_lives.to_str()}${danger}"
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| if model.ch_active {
    prompt = if model.ch_solved {
        if model.ch_round >= 5 { "Final round solved. Type next for the result." } else { "Round solved. Type next for Level ${(model.ch_round + 1).to_str()}." }
    } else {
        challenge_prompt(model.ch_round)
    }
    [challenge_status(model), prompt, "[Challenge] [Hint] [Next] [Help]"]
} else if model.ch_done {
    outcome = if model.ch_won { "YOU WIN!" } else { "GAME OVER" }
    ["Arcade ${outcome} | Score ${model.ch_score.to_str()}/400 Goal | Streak ${model.ch_streak.to_str()} | Lives ${model.ch_lives.to_str()}", "Type challenge, restart or next to play again. [Challenge] [Hint] [Next] [Help]"]
} else {
    [arcade_idle]
}

start_challenge : Model -> Model
start_challenge = |model| {
    seed = model.ch_seed + 1
    started = { ..model, ch_active: Bool.True, ch_done: Bool.False, ch_won: Bool.False, ch_solved: Bool.False, ch_hinted: Bool.False, ch_round: 1, ch_score: 0, ch_streak: 0, ch_lives: 3, ch_seed: seed }
    Commands.succeed(started, "Challenge started (seed ${seed.to_str()}): Score 0/400 Goal, Lives 3. ${challenge_prompt(1)} [Challenge] [Hint] [Next] [Help]")
}

finish_challenge : Model, Bool -> Model
finish_challenge = |model, won| {
    done = { ..model, ch_active: Bool.False, ch_done: Bool.True, ch_won: won }
    outcome = if won { "YOU WIN!" } else { "GAME OVER" }
    text = "${outcome} Final Score ${done.ch_score.to_str()}/400 Goal, Streak ${done.ch_streak.to_str()}, Lives ${done.ch_lives.to_str()}. Type challenge, restart or next to play again. [Challenge] [Hint] [Next] [Help]"
    if won { Commands.succeed(done, text) } else { Commands.fail(done, text) }
}

answer_challenge : Model, Str -> Model
answer_challenge = |model, text| if !model.ch_active {
    Commands.fail(model, "No challenge running. Type challenge to start. [Challenge] [Hint] [Next] [Help]")
} else if model.ch_solved {
    Commands.fail(model, "Round already solved. Type next to continue. [Challenge] [Hint] [Next] [Help]")
} else {
    match size_of(text) {
        Err(_) => Commands.fail(model, "Answer with an AWG gauge like answer 4 or answer 2/0 (no life lost).")
        Ok(size) => {
            fit = challenge_answer(model.ch_round)
            if size.label == fit.label {
                points = 100 + 10 * model.ch_streak
                scored = { ..model, ch_solved: Bool.True, ch_score: model.ch_score + points, ch_streak: model.ch_streak + 1 }
                Commands.succeed(scored, "Correct! ${fit.label} earns +${points.to_str()} points. Score ${scored.ch_score.to_str()}/400 Goal, Streak ${scored.ch_streak.to_str()}, Lives ${scored.ch_lives.to_str()}. Type next to continue.")
            } else {
                lives = if model.ch_lives > 0 { model.ch_lives - 1 } else { 0 }
                hurt = { ..model, ch_streak: 0, ch_lives: lives }
                if lives == 0 {
                    finish_challenge(hurt, Bool.False)
                } else {
                    danger = if lives == 1 { " DANGER: 1 life left!" } else { "" }
                    Commands.fail(hurt, "Wrong — ${size.label} drops too much. Lives ${lives.to_str()} left.${danger} Try again, or hint (-25 points).")
                }
            }
        }
    }
}

hint_challenge : Model -> Model
hint_challenge = |model| if !model.ch_active {
    Commands.fail(model, "No challenge running. Type challenge to start. [Challenge] [Hint] [Next] [Help]")
} else if model.ch_solved {
    Commands.fail(model, "Round already solved. Type next to continue. [Challenge] [Hint] [Next] [Help]")
} else if model.ch_hinted {
    Commands.fail(model, "Hint already used this round. Answer, or next to skip (costs a life).")
} else {
    params = challenge_params(model.ch_round)
    ceiling = (params.volts * params.most * 1000000000) // (2 * params.current * params.run)
    fit = challenge_answer(model.ch_round)
    versus = if fit.area > 331 { "thicker than 12 AWG" } else if fit.area == 331 { "exactly 12 AWG" } else { "thinner than 12 AWG" }
    score = if model.ch_score >= 25 { model.ch_score - 25 } else { 0 }
    hinted = { ..model, ch_hinted: Bool.True, ch_score: score }
    Commands.succeed(hinted, "Hint (-25 points): you need at most ${three(rounded(ceiling, 1000))} mΩ/m, ${versus}. Score ${score.to_str()}/400 Goal.")
}

next_challenge : Model -> Model
next_challenge = |model| if model.ch_done {
    start_challenge(model)
} else if !model.ch_active {
    Commands.fail(model, "No challenge running. Type challenge to start. [Challenge] [Hint] [Next] [Help]")
} else if model.ch_solved {
    if model.ch_round >= 5 {
        finish_challenge(model, model.ch_score >= 400)
    } else {
        advanced = { ..model, ch_round: model.ch_round + 1, ch_solved: Bool.False, ch_hinted: Bool.False }
        Commands.succeed(advanced, "Score ${advanced.ch_score.to_str()}/400 Goal, Streak ${advanced.ch_streak.to_str()}, Lives ${advanced.ch_lives.to_str()}. ${challenge_prompt(advanced.ch_round)}")
    }
} else {
    lives = if model.ch_lives > 0 { model.ch_lives - 1 } else { 0 }
    hurt = { ..model, ch_streak: 0, ch_lives: lives }
    if lives == 0 {
        finish_challenge(hurt, Bool.False)
    } else if model.ch_round >= 5 {
        finish_challenge(hurt, hurt.ch_score >= 400)
    } else {
        advanced = { ..hurt, ch_round: model.ch_round + 1, ch_solved: Bool.False, ch_hinted: Bool.False }
        danger = if lives == 1 { " DANGER: 1 life left!" } else { "" }
        Commands.succeed(advanced, "Skipped — Lives ${lives.to_str()} left.${danger} ${challenge_prompt(advanced.ch_round)}")
    }
}

# --- Snapshots ---

## The original 9-line format. New snapshots append one challenge line;
## legacy snapshots without it still restore, with no challenge running.
legacy_snapshot : Model -> Str
legacy_snapshot = |model| {
    size_line = match model.size {
        NoSize => "wire none"
        Picked(size) => "wire ${size.label}"
    }
    ok_line = if model.ok { "ok 1" } else { "ok 0" }
    Str.join_with(["awg-wire-drop 1", size_line, "metal ${metal_name(model.metal)}", "run ${model.run.to_str()}", "current ${model.current.to_str()}", "volts ${model.volts.to_str()}", "max ${model.most.to_str()}", ok_line, "message ${model.message}"], "\n")
}

bool_num : Bool -> U64
bool_num = |flag| if flag { 1 } else { 0 }

snapshot : Model -> Str
snapshot = |model| "${legacy_snapshot(model)}\nchallenge ${bool_num(model.ch_active).to_str()} ${bool_num(model.ch_done).to_str()} ${bool_num(model.ch_won).to_str()} ${bool_num(model.ch_solved).to_str()} ${bool_num(model.ch_hinted).to_str()} ${model.ch_round.to_str()} ${model.ch_score.to_str()} ${model.ch_streak.to_str()} ${model.ch_lives.to_str()} ${model.ch_seed.to_str()}"

restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, "\n")
    extra = List.drop_first(parts, 9)
    rebuilt = match List.take_first(parts, 9) {
        ["awg-wire-drop 1", size_line, metal_line, run_line, current_line, volts_line, max_line, ok_line, message_line] => {
            chosen = if size_line == "wire none" {
                Ok(NoSize)
            } else {
                match List.find_first(List.concat(awg, metric), |s| "wire ${s.label}" == size_line) {
                    Ok(size) => Ok(Picked(size))
                    Err(_) => Err(Invalid)
                }
            }
            metal = match metal_line {
                "metal copper" => Ok(Copper)
                "metal aluminium" => Ok(Aluminium)
                _ => Err(Invalid)
            }
            match (chosen, metal, field(run_line, "run "), field(current_line, "current "), field(volts_line, "volts "), field(max_line, "max ")) {
                (Ok(s), Ok(m), Ok(r), Ok(c), Ok(v), Ok(x)) if (r == 0 or (r >= 100 and r <= 300000)) and c <= 200000 and v >= 1000 and v <= 1000000 and x >= 1 and x <= 500 and Str.starts_with(message_line, "message ") =>
                    Ok({ size: s, metal: m, run: r, current: c, volts: v, most: x, ok: ok_line == "ok 1", message: Str.from_utf8_lossy(List.drop_first(Str.to_utf8(message_line), 8)), ch_active: Bool.False, ch_done: Bool.False, ch_won: Bool.False, ch_solved: Bool.False, ch_hinted: Bool.False, ch_round: 0, ch_score: 0, ch_streak: 0, ch_lives: 0, ch_seed: 0 })
                _ => Err(Invalid)
            }
        }
        _ => Err(Invalid)
    }
    match (rebuilt, parse_challenge(extra)) {
        (Ok(state), Ok(ch)) => {
            full = { ..state, ch_active: ch.active, ch_done: ch.done, ch_won: ch.won, ch_solved: ch.solved, ch_hinted: ch.hinted, ch_round: ch.round, ch_score: ch.score, ch_streak: ch.streak, ch_lives: ch.lives, ch_seed: ch.seed }
            if snapshot(full) == text or (List.is_empty(extra) and legacy_snapshot(full) == text) { full } else { init(0) }
        }
        _ => init(0)
    }
}

parse_challenge : List(Str) -> Try({ active : Bool, done : Bool, won : Bool, solved : Bool, hinted : Bool, round : U64, score : U64, streak : U64, lives : U64, seed : U64 }, [Invalid])
parse_challenge = |extra| match extra {
    [] => Ok({ active: Bool.False, done: Bool.False, won: Bool.False, solved: Bool.False, hinted: Bool.False, round: 0, score: 0, streak: 0, lives: 0, seed: 0 })
    [line] => match Str.split_on(line, " ") {
        ["challenge", a, d, w, s, h, r, score, streak, lives, seed] => match (digits_of(Str.to_utf8(a)), digits_of(Str.to_utf8(d)), digits_of(Str.to_utf8(w)), digits_of(Str.to_utf8(s)), digits_of(Str.to_utf8(h)), digits_of(Str.to_utf8(r)), digits_of(Str.to_utf8(score)), digits_of(Str.to_utf8(streak)), digits_of(Str.to_utf8(lives)), digits_of(Str.to_utf8(seed))) {
            (Ok(av), Ok(dv), Ok(wv), Ok(sv), Ok(hv), Ok(rv), Ok(score_v), Ok(streak_v), Ok(lives_v), Ok(seed_v)) if av <= 1 and dv <= 1 and wv <= 1 and sv <= 1 and hv <= 1 and rv <= 5 and score_v <= 600 and streak_v <= 5 and lives_v <= 3 and (av == 0 or dv == 0) and (av == 0 or (rv >= 1 and lives_v >= 1)) =>
                Ok({ active: av == 1, done: dv == 1, won: wv == 1, solved: sv == 1, hinted: hv == 1, round: rv, score: score_v, streak: streak_v, lives: lives_v, seed: seed_v })
            _ => Err(Invalid)
        }
        _ => Err(Invalid)
    }
    _ => Err(Invalid)
}

field : Str, Str -> Try(U64, [Invalid])
field = |line, prefix| {
    if Str.starts_with(line, prefix) {
        digits_of(List.drop_first(Str.to_utf8(line), Str.count_utf8_bytes(prefix)))
    } else {
        Err(Invalid)
    }
}

# --- Tests ---

enter : Model, List(Str) -> Model
enter = |model, commands| List.fold(commands, model, |m, command| update(m, 1, command))

fixture = update(init(0), 1, "example")

# The issue's run: 12 AWG copper, 10 A over 15 m one way on 12 V.
expect lines(fixture) == [
    "12 AWG copper: 3.31 mm², 5.211 mΩ/m at 20°C",
    "Ampacity (NEC 310.16, 30°C ambient, up to 3 conductors): 20 A at 60°C, 25 A at 75°C, 30 A at 90°C",
    "Overcurrent protection at most 20 A (NEC 240.4(D))",
    "10 A is within the 60°C rating.",
    "Over 15 m at 10 A, one conductor drops 0.782 V (6.5% of 12 V)",
    "Out and back (30 m of wire), the circuit drops 1.563 V (13.0% of 12 V)",
    "For at most 3.0% out and back, use 4 AWG or thicker.",
    arcade_idle,
]
expect List.take_first(lines(enter(fixture, ["wire 2.5mm2 aluminium", "current 16", "volts 230", "run 50ft"])), 5) == [
    "2.5 mm² aluminium: 2.50 mm², 11.306 mΩ/m at 20°C",
    "NEC 310.16 gives no ampacity for 2.5 mm² aluminium.",
    "Over 15.24 m at 16 A, one conductor drops 2.757 V (1.2% of 230 V)",
    "Out and back (30.48 m of wire), the circuit drops 5.514 V (2.4% of 230 V)",
    "For at most 3.0% out and back, use 2.5 mm² or thicker.",
]
expect List.get(lines(update(fixture, 1, "wire 0000")), 0) == Ok("4/0 AWG copper: 107.22 mm², 0.161 mΩ/m at 20°C")
expect List.get(lines(enter(fixture, ["metal al", "current 18"])), 3) == Ok("18 A needs 75°C insulation and terminals.")
expect List.get(lines(enter(fixture, ["current 28"])), 3) == Ok("28 A needs 90°C insulation; most terminals are rated 75°C, so size up.")
expect List.get(lines(enter(fixture, ["wire 18", "current 200", "run 300"])), 4) == Ok("No size here keeps the drop out and back within 3.0%; shorten the run or raise the voltage.")
expect lines(update(init(0), 1, "wire 14awg")) == [
    "14 AWG copper: 2.08 mm², 8.286 mΩ/m at 20°C",
    "Ampacity (NEC 310.16, 30°C ambient, up to 3 conductors): 15 A at 60°C, 20 A at 75°C, 25 A at 90°C",
    "Overcurrent protection at most 15 A (NEC 240.4(D))",
    "Enter run and current for the voltage drop.",
    arcade_idle,
]

# Typed errors leave the inputs alone.
expect update(fixture, 1, "wire 13").message == "'13' is not a size here. Use AWG 18 to 4/0, like 12 or 1/0, or mm² 0.75 to 120, like 2.5mm2."
expect update(fixture, 1, "run 301").message == "Give the one-way run from 0.1 to 300 m with up to three decimals, like run 15 or run 50ft."
expect update(fixture, 1, "wire 12 gold").message == "Choose copper or aluminium."
expect List.all(["wire 13 aluminium", "run 1m5", "current 1A0", "volts 1V2", "max 3%%", "wire 3mm2", "run 0", "run x", "current 0", "current 201", "volts 0.5", "volts 2000", "max 0", "max 60", "metal tin", "nonsense"], |command| {
    after_state = update(fixture, 1, command)
    !after_state.ok and after_state.metal == fixture.metal and after_state.size == fixture.size and after_state.run == fixture.run and after_state.current == fixture.current and after_state.volts == fixture.volts
})

# Snapshots restore the same state and view.
expect restore(snapshot(fixture)) == fixture
expect {
    busy = enter(fixture, ["wire 2.5mm2 aluminium", "current 16.5", "volts 230", "run 50ft", "max 5", "volts x"])
    restore(snapshot(busy)) == busy
}
expect restore(snapshot(init(0))) == init(0)
expect restore("awg-wire-drop 1\nwire 13 AWG\nmetal copper\nrun 15000\ncurrent 10000\nvolts 12000\nmax 30\nok 1\nmessage hi") == init(0)

# Arcade challenge: seeded rounds, answers from the same drop test as advice.
expect {
    won = enter(init(0), ["challenge", "answer 4", "next", "answer 2", "next", "guess 2/0", "next", "answer 3/0", "next", "answer 3/0", "next"])
    won.ch_done and won.ch_won and !won.ch_active and won.ch_score == 600 and won.ch_streak == 5 and won.ch_lives == 3 and won.message == "YOU WIN! Final Score 600/400 Goal, Streak 5, Lives 3. Type challenge, restart or next to play again. [Challenge] [Hint] [Next] [Help]"
}
expect {
    lost = enter(init(0), ["challenge", "answer 18", "answer 16", "answer 14"])
    lost.ch_done and !lost.ch_won and lost.ch_lives == 0 and lost.ch_score == 0
}
expect List.get(lines(enter(init(0), ["challenge", "answer 18", "answer 16"])), 0) == Ok("Arcade Level 1/5 | Score 0/400 Goal | Streak 0 | Lives 1 DANGER: 1 life left!")
expect {
    hinted = enter(init(0), ["challenge", "answer 4", "next", "hint"])
    hinted.ch_score == 75 and hinted.ch_hinted and hinted.message == "Hint (-25 points): you need at most 0.600 mΩ/m, thicker than 12 AWG. Score 75/400 Goal." and update(hinted, 1, "hint").ch_score == 75
}
expect List.get(lines(enter(init(0), ["challenge", "answer 4", "next"])), 1) == Ok("Level 2/5: copper run 30 m one way, 20 A, 24 V supply, max 3.0% drop out and back. Answer with the thinnest AWG gauge, like answer 4 or answer 2/0.")
expect {
    skipped = enter(init(0), ["challenge", "next"])
    skipped.ch_active and skipped.ch_round == 2 and skipped.ch_lives == 2 and skipped.ch_streak == 0
}
expect {
    restarted = enter(init(0), ["challenge", "answer 4", "next", "answer 2", "next", "answer 2/0", "next", "answer 3/0", "next", "answer 3/0", "next", "next"])
    restarted.ch_active and restarted.ch_round == 1 and restarted.ch_score == 0 and restarted.ch_lives == 3 and restarted.ch_seed == 2
}
expect {
    playing = enter(fixture, ["challenge", "answer banana", "answer 4"])
    playing.ch_lives == 3 and playing.ch_score == 100 and playing.size == fixture.size and playing.run == fixture.run and playing.current == fixture.current and playing.volts == fixture.volts and !update(init(0), 1, "answer 4").ok
}
expect {
    mid = enter(init(0), ["challenge", "hint", "answer 4", "next"])
    restore(snapshot(mid)) == mid
}
# Legacy 9-line snapshots (no challenge line) still restore.
expect restore("awg-wire-drop 1\nwire 12 AWG\nmetal copper\nrun 15000\ncurrent 10000\nvolts 12000\nmax 30\nok 1\nmessage Supply 12 V.") == fixture
